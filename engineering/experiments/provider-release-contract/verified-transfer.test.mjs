import test from 'node:test';
import assert from 'node:assert/strict';
import {createServer} from 'node:http';
import {createHash} from 'node:crypto';
import {mkdtemp, readFile, writeFile, readdir, rm} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {registerHooks} from 'node:module';
registerHooks({resolve(specifier, context, next){
  if(specifier==='./github-release.js' && context.parentURL===new URL('./verified-transfer.ts',import.meta.url).href) return next('./github-release.ts',context);
  return next(specifier,context);
}});
const {verifiedTransfer, TransferHttpError}=await import('./verified-transfer.ts');
const bytes=Buffer.from('complete file payload');
const sha=createHash('sha256').update(bytes).digest('hex');
const opts={timeoutMs:5000,userAgent:'AthenaFixture/1'};
test('verify full transfer, reject incomplete/mismatched and keep last-good destination',async()=>{
  const dir=await mkdtemp(join(tmpdir(),'athena-transfer-'));
  const server=createServer((req,res)=>{
    if(req.url==='/partial'){res.writeHead(200,{'Content-Length':bytes.length+10});res.write(bytes);return res.destroy();}
    if(req.url==='/throttled'){res.writeHead(429,{'Retry-After':'120'});return res.end();}
    res.writeHead(200);res.write(bytes.subarray(0,5));res.end(bytes.subarray(5));
  });
  await new Promise(resolve=>server.listen(0,'127.0.0.1',resolve));
  const url=`http://127.0.0.1:${server.address().port}`;
  const dl={url,filename:'asset.zip',expectedSizeBytes:bytes.length,expectedSha256:sha};
  try {
    await writeFile(join(dir,'asset.zip'),'last good');
    for(const [request,options] of [[{...dl,expectedSha256:'0'.repeat(64)},opts],[{...dl,expectedSizeBytes:bytes.length+1},opts],[{...dl,url:url+'/partial'},opts],[{url,filename:'asset.zip'},{...opts,maxBytes:5}],[{...dl,filename:'../asset.zip'},opts]]){
      await assert.rejects(verifiedTransfer(request,dir,options));
      assert.equal(await readFile(join(dir,'asset.zip'),'utf8'),'last good');
      assert.deepEqual(await readdir(dir),['asset.zip']);
    }
    await assert.rejects(verifiedTransfer({...dl,url:url+'/throttled'},dir,opts),err=>err instanceof TransferHttpError&&err.status===429&&err.retryAfterMs===120000);
    const result=await verifiedTransfer(dl,dir,opts);
    assert.equal(result.sha256,sha);assert.equal(result.sizeBytes,bytes.length);assert.deepEqual(await readFile(result.localPath),bytes);assert.deepEqual(await readdir(dir),['asset.zip']);
  }finally{await new Promise(resolve=>server.close(resolve));await rm(dir,{recursive:true,force:true});}
});

test('SHA-512 verifies before publication, rejects redirects and preserves last-good content',async()=>{
  const dir=await mkdtemp(join(tmpdir(),'athena-sha512-'));
  let redirected=0;
  const sha512=createHash('sha512').update(bytes).digest('hex');
  const server=createServer((req,res)=>{
    if(req.url==='/redirect'){res.writeHead(302,{Location:'/target'});return res.end();}
    if(req.url==='/target')redirected++;
    res.writeHead(200);res.write(bytes.subarray(0,5));res.end(bytes.subarray(5));
  });
  await new Promise(resolve=>server.listen(0,'127.0.0.1',resolve));
  const url='http://127.0.0.1:'+server.address().port;
  const request={url,filename:'example.jar',expectedSizeBytes:bytes.length,expectedSha512:sha512,redirect:'error'};
  const file=join(dir,request.filename);
  try {
    await writeFile(file,'last good');
    await assert.rejects(verifiedTransfer({...request,expectedSha512:'0'.repeat(128)},dir,opts),/SHA-512 mismatch/);
    await assert.rejects(verifiedTransfer({...request,url:url+'/redirect'},dir,opts));
    assert.equal(redirected,0);
    assert.equal(await readFile(file,'utf8'),'last good');
    assert.deepEqual(await readdir(dir),[request.filename]);
    const result=await verifiedTransfer(request,dir,opts);
    assert.equal(result.sha512,sha512);
    assert.equal(result.sha256,sha);
    assert.deepEqual(await readFile(file),bytes);
  }finally{await new Promise(resolve=>server.close(resolve));await rm(dir,{recursive:true,force:true});}
});

test('opt-in exact transfer resumes one identity stream or restarts without appending a 200',async()=>{
  const dir=await mkdtemp(join(tmpdir(),'athena-same-asset-'));
  const tag='"release-v1"';
  const offset=7;
  const modes=['resume','restart','wrong-range','changed-validator','416','wrong-digest','weak','no-retry','compressed'];
  const calls=new Map();
  const server=createServer((req,res)=>{
    const mode=req.url.slice(1);
    const previous=calls.get(mode)??[];
    calls.set(mode,[...previous,req.headers]);
    if(!previous.length){
      res.writeHead(200,{'Content-Length':bytes.length,ETag:mode==='weak'?'W/'+tag:tag});
      res.write(bytes.subarray(0,offset),()=>setTimeout(()=>res.destroy(),65));
    } else if(mode==='restart'){
      res.writeHead(200,{ETag:'"release-v2"'});res.end(bytes);
    } else if(mode==='416'){
      res.writeHead(416,{'Content-Range':`bytes */${bytes.length}`});res.end();
    } else {
      const headers={
        ETag:mode==='changed-validator'?'"release-v2"':tag,
        'Content-Range':`bytes ${mode==='wrong-range'?offset+1:offset}-${bytes.length-1}/${bytes.length}`,
        ...(mode==='compressed'?{'Content-Encoding':'gzip'}:{}),
      };
      res.writeHead(206,headers);
      res.end(mode==='wrong-digest'?Buffer.alloc(bytes.length-offset,42):bytes.subarray(offset));
    }
  });
  await new Promise(resolve=>server.listen(0,'127.0.0.1',resolve));
  const url='http://127.0.0.1:'+server.address().port;
  const output=join(dir,'optional-archive.zip');
  const expectedSha512=createHash('sha512').update(bytes).digest('hex');
  const request={filename:'optional-archive.zip',expectedSizeBytes:bytes.length,expectedSha256:sha,expectedSha512};
  try {
    for (const mode of modes){
      await writeFile(output,'last good');
      const result=verifiedTransfer({...request,url:url+'/'+mode},dir,{...opts,resumeOnce:mode!=='no-retry'});
      if(mode==='resume'||mode==='restart'){
        const receipt=await result;
        assert.equal(receipt.sha256,sha);
        assert.equal(receipt.sha512,expectedSha512);
        assert.deepEqual(await readFile(output),bytes);
      } else {
        await assert.rejects(result);
        assert.equal(await readFile(output,'utf8'),'last good');
      }
      const seen=calls.get(mode);
      assert.equal(seen[0].range,undefined,mode);
      if(mode==='weak'||mode==='no-retry'){assert.equal(seen.length,1,mode);}
      else {
        assert.equal(seen.length,2,mode);
        assert.equal(seen[0]['accept-encoding'],'identity');
        assert.equal(seen[1].range,`bytes=${offset}-`,mode);
        assert.equal(seen[1]['if-range'],tag,mode);
      }
      assert.deepEqual(await readdir(dir),['optional-archive.zip'],mode);
    }
    await assert.rejects(verifiedTransfer({filename:request.filename,url},dir,{...opts,resumeOnce:true}),/exact expected size and digest/);
    await assert.rejects(verifiedTransfer({...request,url,headers:{range:'bytes=7-'}},dir,{...opts,resumeOnce:true}),/Range headers are controlled/);
  } finally {await new Promise(resolve=>server.close(resolve));await rm(dir,{recursive:true,force:true});}
});
