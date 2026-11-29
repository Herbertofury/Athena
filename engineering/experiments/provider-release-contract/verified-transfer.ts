/** Athena shared transfer contract: one backpressure-aware, verified staging path. */
import { createHash } from 'node:crypto';
import { createReadStream, createWriteStream } from 'node:fs';
import { mkdir, mkdtemp, rename, rm, stat } from 'node:fs/promises';
import { join } from 'node:path';
import { Readable, Transform } from 'node:stream';
import { pipeline } from 'node:stream/promises';
import { portableFilename } from './github-release.js';

export interface TransferRequest {
  url: string;
  filename: string;
  headers?: Record<string, string>;
  expectedSizeBytes?: number;
  expectedSha256?: string;
  expectedSha512?: string;
  redirect?: 'error';
}
export interface TransferOptions { timeoutMs: number; maxBytes?: number; userAgent: string; resumeOnce?: boolean }

export class TransferHttpError extends Error {
  status: number;
  retryAfterMs?: number;
  constructor(status: number, retryAfter: string | null) {
    super(`HTTP ${status}`);
    this.status = status;
    if (retryAfter) {
      const delay = /^\d+$/.test(retryAfter) ? Number(retryAfter) * 1000 : Date.parse(retryAfter) - Date.now();
      if (Number.isFinite(delay)) this.retryAfterMs = Math.max(0, delay);
    }
  }
}

export async function verifiedTransfer(request: TransferRequest, outDir: string, options: TransferOptions) {
  const {filename, expectedSizeBytes, expectedSha256, expectedSha512, redirect} = request;
  if (!portableFilename(filename)) throw new Error('Invalid portable download filename');
  if (expectedSizeBytes !== undefined && (!Number.isSafeInteger(expectedSizeBytes) || expectedSizeBytes < 0)) throw new Error('Invalid expected size');
  if (expectedSha256 !== undefined && !/^[a-f0-9]{64}$/i.test(expectedSha256)) throw new Error('Invalid expected SHA-256');
  if (expectedSha512 !== undefined && !/^[a-f0-9]{128}$/i.test(expectedSha512)) throw new Error('Invalid expected SHA-512');
  const maxBytes = options.maxBytes ?? 0;
  if (options.resumeOnce && (expectedSizeBytes === undefined || !(expectedSha256 || expectedSha512))) {
    throw new Error('Resumable transfer requires an exact expected size and digest');
  }
  if (maxBytes > 0 && expectedSizeBytes !== undefined && expectedSizeBytes > maxBytes) throw new Error('File exceeds configured size limit');
  await mkdir(outDir, {recursive:true});
  const stage = await mkdtemp(join(outDir, '.transfer-'));
  const partial = join(stage, 'body.part');
  const destination = join(outDir, filename);
  try {
    const signal = AbortSignal.timeout(options.timeoutMs);
    if (options.resumeOnce) {
      const receipt = await resumableStage(request, partial, options, signal);
      signal.throwIfAborted();
      await rename(partial, destination);
      return {success:true, localPath:destination, filename, ...receipt};
    }
    const response = await fetch(request.url, {headers:{'User-Agent':options.userAgent, ...request.headers}, signal, redirect});
    if (response.status !== 200 || !response.body) {
      await response.body?.cancel().catch(()=>{});
      throw new TransferHttpError(response.status, response.headers.get('Retry-After'));
    }
    const hash = createHash('sha256');
    const hash512 = expectedSha512 === undefined ? undefined : createHash('sha512');
    let sizeBytes = 0;
    const meter = new Transform({transform(chunk: Buffer, _encoding, done) {
      sizeBytes += chunk.length;
      if ((maxBytes > 0 && sizeBytes > maxBytes) || (expectedSizeBytes !== undefined && sizeBytes > expectedSizeBytes)) return done(new Error('Downloaded file exceeds expected size or configured limit'));
      hash.update(chunk);
      hash512?.update(chunk);
      done(null, chunk);
    }});
    await pipeline(Readable.fromWeb(response.body as Parameters<typeof Readable.fromWeb>[0]), meter, createWriteStream(partial, {flags:'wx'}), {signal});
    const sha256 = hash.digest('hex');
    const sha512 = hash512?.digest('hex');
    if (expectedSizeBytes !== undefined && expectedSizeBytes !== sizeBytes) throw new Error('Download size mismatch');
    if (expectedSha256 !== undefined && expectedSha256.toLowerCase() !== sha256) throw new Error('Download SHA-256 mismatch');
    if (expectedSha512 !== undefined && expectedSha512.toLowerCase() !== sha512) throw new Error('Download SHA-512 mismatch');
    // Same-filesystem publication only after the writer closes and checks pass.
    await rename(partial, destination);
    return {success:true, localPath:destination, filename, sizeBytes, sha256, ...(sha512 ? {sha512} : {})};
  } finally {
    await rm(stage, {recursive:true, force:true});
  }
}

/** One safe recovery in the same explicit transfer; no saved credentials or partial state. */
async function resumableStage(request: TransferRequest, stage: string, options: TransferOptions, signal: AbortSignal) {
  const total = request.expectedSizeBytes!;
  const headers = new Headers({'User-Agent': options.userAgent, ...request.headers});
  if (headers.has('range') || headers.has('if-range')) throw new Error('Range headers are controlled by the transfer');
  // The Range offsets below refer to identity representation bytes as written.
  headers.set('Accept-Encoding', 'identity');
  const get = () => fetch(request.url, {headers, signal, redirect:'error'});
  const initial = await get();
  async function reject(response: Response, message?: string): Promise<never> {
    await response.body?.cancel().catch(()=>{});
    if (message) throw new Error(message);
    throw new TransferHttpError(response.status, response.headers.get('Retry-After'));
  }
  const identity = (response: Response) => {
    const coding = response.headers.get('Content-Encoding');
    return coding === null || coding.toLowerCase() === 'identity';
  };
  if (initial.status !== 200 || !initial.body) return reject(initial);
  if (!identity(initial) || initial.headers.has('Content-Range')) return reject(initial, 'Invalid initial representation');
  const tag = initial.headers.get('ETag');
  const strong = tag !== null && /^"[\x21\x23-\x7e]*"$/.test(tag);
  const transport = {sourceError: undefined as unknown};
  async function write(response: Response, offset: number, recovery: boolean) {
    const reader = response.body!.getReader();
    const source = Readable.from((async function* () {
      try {
        while (true) {
          let part: ReadableStreamReadResult<Uint8Array>;
          try { part = await reader.read(); }
          catch (error) { if (!recovery) transport.sourceError = error; throw error; }
          if (part.done) break;
          yield Buffer.from(part.value);
        }
      } finally {
        // The generator owns the reader; a refused writer also closes the body.
        await reader.cancel().catch(()=>{});
        reader.releaseLock();
      }
    })(), {objectMode:false});
    let size = offset;
    const meter = new Transform({transform(chunk: Buffer, _encoding, done) {
      size += chunk.length;
      if (size > total) return done(new Error('Downloaded file exceeds expected size or configured limit'));
      done(null, chunk);
    }});
    await pipeline(source, meter, createWriteStream(stage, {flags:offset ? 'a' : recovery ? 'w' : 'wx'}), {signal});
  }
  try {
    await write(initial, 0, false);
  } catch (error) {
    signal.throwIfAborted();
    if (error !== transport.sourceError || !strong) throw error;
    const offset = (await stat(stage)).size;
    if (offset <= 0 || offset >= total) throw error;
    headers.set('Range', `bytes=${offset}-`);
    headers.set('If-Range', tag);
    const response = await get();
    if ((response.status !== 206 && response.status !== 200) || !response.body) return reject(response);
    if (!identity(response)) return reject(response, 'Resumed response is not identity encoded');
    if (response.status === 206) {
      if (response.headers.get('ETag') !== tag || response.headers.get('Content-Range') !== `bytes ${offset}-${total-1}/${total}`) {
        return reject(response, 'Unexpected Content-Range or strong validator');
      }
      await write(response, offset, true);
    } else {
      if (response.headers.has('Content-Range')) return reject(response, 'Full response carried a Content-Range');
      await write(response, 0, true);
    }
  }
  // Verify the actual staged bytes, including a restarted full response or both ranges.
  const hash = createHash('sha256');
  const extra = request.expectedSha512 ? createHash('sha512') : undefined;
  let sizeBytes = 0;
  for await (const chunk of createReadStream(stage, {signal})) {
    sizeBytes += chunk.length;
    if (sizeBytes > total) throw new Error('Staged file exceeds expected size');
    hash.update(chunk); extra?.update(chunk);
  }
  if (sizeBytes !== total) throw new Error('Download size mismatch');
  const sha256 = hash.digest('hex');
  const sha512 = extra?.digest('hex');
  if (request.expectedSha256 && request.expectedSha256.toLowerCase() !== sha256) throw new Error('Download SHA-256 mismatch');
  if (request.expectedSha512 && request.expectedSha512.toLowerCase() !== sha512) throw new Error('Download SHA-512 mismatch');
  return {sizeBytes, sha256, ...(sha512 ? {sha512} : {})};
}
