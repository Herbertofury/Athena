const $ = id => document.getElementById(id);
const element = (tag, text) => Object.assign(document.createElement(tag), {textContent:text});
const limit = 16 * 1024 * 1024;
let job, result, reviewedFile, comparisonGeneration = 0;
let projectJob, candidateJob, projectSelection, recipeGeneration = 0;
let preparationButton;
const label = key => key.replace(/([a-z])([A-Z])/g, '$1 $2').replaceAll('_', ' ').replace(/^./, c => c.toUpperCase());
const count = n => n === null ? 'Not recorded' : typeof n === 'boolean' ? (n ? 'Yes' : 'No') : n.toLocaleString();
const lifecycleKinds = new Map([
  ['groups','groups'], ['smartCollections','smart_collections'], ['integrityFindings','integrity_findings'],
]);

const nullableNumber = new Set(['retained','export_cap','source_reported','omitted','source_reported_open','open','closed','unrecognized']);
const optionalHash = new Set(['exact_input_sha256','selected_gzip_sha256']);
const hash = text => typeof text === 'string' && /^[a-f0-9]{64}$/.test(text);
const nonnegative = value => Number.isSafeInteger(value) && value >= 0;
const plain = value => value !== null && typeof value === 'object' && Object.getPrototypeOf(value) === Object.prototype;

// The local browser may save a *count-only* receipt. Treat the whole engine
// response as unaccepted until it matches the versioned Rust wire contract.
const sliceKinds = 'providers projects chats turns turnRevisions outputSnapshots files knowledgeItems knowledgeSources projectContinuity events checkpoints syncReceipts catalogRuns groups smartCollections projectBaselines integrityFindings'.split(' ');
const nullableCount = value => value === null || nonnegative(value);
const bool = value => typeof value === 'boolean';
const exactKeys = (value, keys) => plain(value) && Object.keys(value).length === keys.length &&
  keys.every(key => Object.hasOwn(value, key));
const counts = (value, keys, check = nonnegative) =>
  exactKeys(value, keys) && keys.every(key => check(value[key]));
const artifactKeys = 'linked_to_exported_chat chat_not_in_export provider_download_bucket no_chat_link unrecognized_row'.split(' ');
const lifecycleKeys = 'source_reported_open open closed unrecognized matches_reported_open'.split(' ');
const scope = 'Read-only counts, basic turn references and artifact-to-chat links. Missing means absent in this export, not missing from the original application. No content validated for restoration, no import, no remote or provider actions, and no retirement decision.';

function acceptedReceipt(report, fingerprint) {
  const baseKeys = 'schema source_schema writer_reviewed_at slices references artifact_references lifecycle scope'.split(' ');
  if (fingerprint) {
    baseKeys.push('exact_input_sha256');
    if (report && Object.hasOwn(report, 'selected_gzip_sha256')) baseKeys.push('selected_gzip_sha256');
  }
  return exactKeys(report, baseKeys) && report.schema === 'athena-constellation-v7-review' &&
    report.source_schema === 7 && typeof report.writer_reviewed_at === 'string' &&
    /^[a-f0-9]{40}$/.test(report.writer_reviewed_at) && report.scope === scope &&
    (!fingerprint || (hash(report.exact_input_sha256) &&
      (!Object.hasOwn(report, 'selected_gzip_sha256') || hash(report.selected_gzip_sha256)))) &&
    Array.isArray(report.slices) && report.slices.length === sliceKinds.length &&
    report.slices.every((row, i) =>
      exactKeys(row, ['kind','cap_reached','retained','export_cap','source_reported','omitted']) &&
      row.kind === sliceKinds[i] && bool(row.cap_reached) &&
      ['retained','export_cap','source_reported','omitted'].every(key => nullableCount(row[key]))) &&
    counts(report.references, 'turns_without_exported_chat revisions_without_exported_turn revisions_with_conflicting_chat best_revision_not_exported best_revision_points_to_other_turn'.split(' ')) &&
    exactKeys(report.artifact_references, ['files','output_snapshots']) &&
    Object.values(report.artifact_references).every(value => counts(value, artifactKeys)) &&
    exactKeys(report.lifecycle, ['groups','smart_collections','integrity_findings']) &&
    Object.values(report.lifecycle).every(value => exactKeys(value, lifecycleKeys) &&
      lifecycleKeys.slice(0, -1).every(key => nullableCount(value[key])) &&
      (value.matches_reported_open === null || bool(value.matches_reported_open)));
}

async function readBoundedBody(response, byteLimit) {
  const reader = response.body?.getReader();
  if (!reader) throw Error('Missing local response body');
  let bytes = new Uint8Array(Math.min(16 * 1024, byteLimit));
  let used = 0;
  try {
    while (true) {
      const {done,value} = await reader.read();
      if (done) return bytes.subarray(0,used);
      if (value.byteLength > byteLimit - used) {
        // Stop immediately; the producer does not have to acknowledge cancel.
        void reader.cancel().catch(() => {});
        throw Error('Unexpected local response size');
      }
      const needed = used + value.byteLength;
      if (needed > bytes.byteLength) {
        const grown = new Uint8Array(Math.min(byteLimit,Math.max(needed,bytes.byteLength*2)));
        grown.set(bytes.subarray(0,used));
        bytes = grown;
      }
      bytes.set(value,used);
      used += value.byteLength;
    }
  } finally {reader.releaseLock();}
}

async function readJson(response, limit) {
  const bytes = await readBoundedBody(response, limit);
  return JSON.parse(new TextDecoder('utf-8',{fatal:true}).decode(bytes));
}

const localReviewErrors = new Set([
  'Source collection does not match its reported total or the v7 export bounds',
  'Empty or duplicate source record ID', 'Export exceeds the 16 MiB review budget',
  'Invalid v7 export structure', 'Unrecognized source schema; only Constellation v7 is supported',
  'Selected export exceeds the 16 MiB review budget', 'Invalid or truncated gzip export',
  'Expanded gzip exceeds the 16 MiB review budget', 'Gzip export contains trailing bytes or multiple members',
]);
async function localReviewError(response) {
  if (response.status === 422) {
    const error = await readJson(response, 1024).catch(()=>null);
    return exactKeys(error,['error']) && localReviewErrors.has(error.error) ?
      error.error : 'The local engine refused this backup. The selected file was not changed.';
  }
  // The status is sufficient, and the unused response body must not keep streaming.
  void response.body?.cancel().catch(()=>{});
  return ({413:'File exceeds the local review budget.',429:'Another review is still finishing. Try again shortly.',
    408:'Review timed out.'}[response.status] || 'Local review unavailable.');
}

function compareReports(text, latest) {
  const prior = JSON.parse(text);
  // Accept exact receipts from Athena, not JSON with duplicate keys,
  // extra sensitive fields, or different interpretation/version.
  if (text.trim() !== JSON.stringify(prior, null, 2) || !plain(prior) ||
      prior.schema !== latest.schema || prior.source_schema !== latest.source_schema ||
      prior.writer_reviewed_at !== latest.writer_reviewed_at || prior.scope !== latest.scope ||
      [...optionalHash].some(k => Object.hasOwn(prior,k) && !hash(prior[k])) ||
      (prior.selected_gzip_sha256 && !prior.exact_input_sha256)) throw Error('Unrecognized receipt');
  const {exact_input_sha256: oldJson, selected_gzip_sha256: oldArchive, ...oldCounts} = prior;
  const {exact_input_sha256: newJson, selected_gzip_sha256: newArchive, ...newCounts} = latest;
  const differences = [];
  const visit = (before, after, key, prefix) => {
    if (Array.isArray(after)) {
      if (!Array.isArray(before) || before.length !== after.length) throw Error('Invalid collections');
      after.forEach((row,i) => visit(before[i],row,'',prefix + label(row.kind) + ' / '));
    } else if (plain(after)) {
      const keys = Object.keys(after);
      if (!plain(before) || Object.keys(before).length !== keys.length || !keys.every(k => Object.hasOwn(before,k)))
        throw Error('Invalid receipt fields');
      keys.forEach(k => visit(before[k],after[k],k, prefix + (plain(after[k]) ? label(k)+' / ' : '')));
    } else if (typeof after === 'string') {
      if (before !== after) throw Error('Unsupported receipt schema');
    } else {
      const valid = nullableNumber.has(key) ? before === null || nonnegative(before) :
        key === 'matches_reported_open' ? before === null || typeof before === 'boolean' :
        typeof after === 'boolean' ? typeof before === 'boolean' : nonnegative(before);
      if (!valid) throw Error('Invalid receipt value');
      if (before !== after) differences.push(`${prefix}${label(key)}: ${count(before)} → ${count(after)}`);
    }
  };
  visit(oldCounts,newCounts,'','');
  const fingerprints = [
    oldJson && newJson && `Decoded JSON fingerprints ${oldJson === newJson ? 'match' : 'differ'}.`,
    oldArchive && newArchive && `Selected gzip fingerprints ${oldArchive === newArchive ? 'match' : 'differ'}.`
  ].filter(Boolean);
  return {differences, fingerprints};
}

function clearComparison() {
  comparisonGeneration++;
  $('previous').value = '';
  $('diff').disabled = true;
  $('compare-status').textContent = '';
  $('differences').replaceChildren();
}
$('previous').addEventListener('change', () => {
  comparisonGeneration++;
  $('diff').disabled = !result || !$('previous').files[0];
  $('compare-status').textContent = '';
  $('differences').replaceChildren();
});
$('diff').addEventListener('click', async () => {
  const saved = $('previous').files[0], latest = result, generation = ++comparisonGeneration;
  if (!saved || !latest) return;
  $('diff').disabled = true;
  $('differences').replaceChildren();
  $('compare-status').textContent = 'Comparing counts…';
  try {
    if (!saved.size || saved.size > 32 * 1024) throw Error('Receipt size unsupported');
    const raw = new TextDecoder('utf-8',{fatal:true}).decode(await saved.arrayBuffer());
    const {differences,fingerprints} = compareReports(raw,latest);
    if (generation !== comparisonGeneration) return;
    $('differences').replaceChildren(...differences.map(line=>element('li',line)));
    $('compare-status').textContent = (differences.length ? `${differences.length} reported values changed.` : 'No reported counts or limits changed.') +
      ' ' + (fingerprints.length ? fingerprints.join(' ') : 'No shared fingerprints to compare.');
  } catch {
    if (generation === comparisonGeneration) $('compare-status').textContent = 'Receipt refused. Select an unchanged Athena count-only JSON receipt within 32 KiB.';
  } finally {
    if (generation === comparisonGeneration) $('diff').disabled = false;
  }
});

function renderCollections(receipt = result) {
  const collections = receipt.slices.map(slice => {
    const lifecycle = receipt.lifecycle[lifecycleKinds.get(slice.kind)];
    const warnings = [];
    if (slice.retained === null) warnings.push('Absent from this export');
    if (slice.omitted > 0) warnings.push(`Known omissions: ${count(slice.omitted)}`);
    if (slice.cap_reached) warnings.push(`Reached the writer\u2019s limit (${count(slice.export_cap)})`);
    if (lifecycle?.matches_reported_open === false) warnings.push(
      `Open count differs: source reports ${count(lifecycle.source_reported_open)}; this export shows ${count(lifecycle.open)}.`);
    if (lifecycle?.unrecognized > 0) warnings.push(
      `Unrecognized lifecycle records: ${count(lifecycle.unrecognized)}. The open total cannot be verified.`);
    return {slice,warnings};
  });
  const needsReview = collections.filter(({warnings}) => warnings.length > 0);
  const rows = $('attention').checked ? needsReview : collections;
  $('collections').replaceChildren(...rows.map(({slice:s,warnings}) => {
    const card = document.createElement('article');
    card.className = 'record-panel';
    card.append(element('h3', label(s.kind)));
    if (s.retained !== null) card.append(element('p', `${count(s.retained)} retained`));
    if (s.source_reported !== null) card.append(element('p', `Source reported: ${count(s.source_reported)}`));
    for (const warning of warnings) card.append(element('p', warning));
    return card;
  }));
  $('summary').textContent = `${rows.length} of ${collections.length} collections shown. ${needsReview.length} need review.`;
}

$('attention').addEventListener('change', () => { if (result) renderCollections(); });
$('backup').addEventListener('change', () => {
  job?.abort();
  job = result = reviewedFile = undefined;
  clearProjectSelection();
  $('project-selector').hidden = true;
  clearComparison();
  $('result').hidden = true;
  $('start').disabled = false;
  $('cancel').disabled = true;
  $('status').textContent = 'Selection changed. Review it when ready.';
});
$('cancel').addEventListener('click', () => {
  job?.abort();
  job = undefined;
  $('start').disabled = false;
  $('cancel').disabled = true;
  $('status').textContent = 'Review canceled. The original was not changed.';
});
$('review').addEventListener('submit', async event => {
  event.preventDefault();
  if (job) return;
  result = reviewedFile = undefined;
  clearProjectSelection();
  $('project-selector').hidden = true;
  clearComparison();
  $('result').hidden = true;
  const file = $('backup').files[0];
  if (!file || file.size === 0 || file.size > limit) {
    $('status').textContent = 'Select a nonempty file no larger than 16 MiB.';
    return;
  }
  const current = job = new AbortController();
  const fingerprint = $('fingerprint').checked;
  $('start').disabled = true;
  $('cancel').disabled = false;
  $('status').textContent = 'Checking the backup in your local Athena process…';
  try {
    const response = await fetch('/api/migration/constellation/review' + (fingerprint ? '?fingerprint=1' : ''), {
      method:'POST', headers:{'Content-Type':'application/octet-stream','X-Atlas-Request':'local-ui'},
      body:file, signal:current.signal, redirect:'error', cache:'no-store'
    });
    if (job !== current) return;
    if (!response.ok) {
      const error = await localReviewError(response);
      if (job === current) $('status').textContent = error;
      return;
    }
    const report = await readJson(response, 32 * 1024).catch(()=>null);
    if (job !== current) return;
    if (!acceptedReceipt(report, fingerprint)) {
      $('status').textContent = 'The local review returned an unsupported receipt. No review or staging was opened.';
      return;
    }
    const details = [];
    function append(prefix, group) {
      for (const [key,value] of Object.entries(group)) {
        const name = prefix + label(key);
        if (value !== null && typeof value === 'object') append(name + ' / ', value);
        else details.push(element('dt', name), element('dd', count(value)));
      }
    }
    append('', report.references);
    append('Artifact / ', report.artifact_references);
    append('Lifecycle / ', report.lifecycle);
    $('details').replaceChildren(...details);
    $('hashes').textContent = fingerprint ? [
      report.exact_input_sha256 && `JSON SHA-256: ${report.exact_input_sha256}`,
      report.selected_gzip_sha256 && `Selected gzip SHA-256: ${report.selected_gzip_sha256}`
    ].filter(Boolean).join(' · ') : 'Fingerprints omitted.';
    renderCollections(report);
    result = report;
    reviewedFile = file;
    $('project-selector').hidden = false;
    $('result').hidden = false;
    $('status').textContent = 'Review complete. No data was imported.';
  } catch {
    if (job === current) $('status').textContent = 'No result. Check that the local Athena process is running.';
  } finally {
    if (job === current) {
      job = undefined;
      $('start').disabled = false;
      $('cancel').disabled = true;
    }
  }
});
$('save').addEventListener('click', () => {
  if (!result) return;
  const link = document.createElement('a');
  const url = URL.createObjectURL(new Blob([JSON.stringify(result, null, 2)+'\n'], {type:'application/json'}));
  link.href = url;
  link.download = 'athena-constellation-counts.json';
  link.click();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
});

const stages = ['idea','research','building','testing','released','paused'];
const ownershipTypes = ['own','followed'];
function clearProjectSelection() {
  projectJob?.abort();
  projectJob = projectSelection = undefined;
  invalidateCandidate();
  for (const id of ['project-rows','picked-rows']) $(id).replaceChildren();
  $('project-recipe').reset();
  $('project-search').reset();
  $('project-search').hidden = $('project-recipe').hidden = true;
  $('project-picked').open = false;
  $('picked-count').textContent = 'Review selected projects (0)';
  $('project-status').textContent = '';
  $('load-projects').disabled = $('search-projects').disabled = false;
}
function choice(options, hint, accessibleName) {
  const select = document.createElement('select');
  select.setAttribute('aria-label',accessibleName);
  select.append(new Option(hint,''));
  for (const [value,text] of options) select.append(new Option(text,value));
  return select;
}
function updatePicked(view) {
  $('picked-count').textContent = `Review selected projects (${view.selected.size})`;
  const rows = [...view.selected.values()].map(p=>{
    const row=element('li',`${p.name} · ${p.stage || 'Choose a stage'} · ${p.ownership || 'Choose ownership'} `);
    const remove=element('button','Remove');remove.type='button';
    remove.setAttribute('aria-label','Remove selected '+p.name+' · '+p.id);
    remove.addEventListener('click',()=>{
      view.selected.delete(p.id);
      invalidateCandidate();
      renderProjectRows(view);
      $('picked-count').focus();
    });
    row.append(remove);return row;
  });
  $('picked-rows').replaceChildren(...rows);
}
function renderProjectRows(view) {
  $('project-rows').replaceChildren(...view.projects.map((p,i)=>{
    const row = document.createElement('fieldset');
    const date = new Date(p.at);
    row.append(element('legend',`${i+1}. ${p.name}`),element('p',
      `Updated: ${Number.isFinite(date.getTime())?date.toISOString():p.at}`));
    const check = document.createElement('input');check.type = 'checkbox';
    const selection = element('label',' Include this workspace project');selection.prepend(check);
    const stage = choice(stages.map(s=>[s,s]),'Choose a stage',`Stage for project ${i+1}`);
    const ownership = choice([['own','My project'],['followed','Following']],'Choose ownership',`Ownership for project ${i+1}`);
    const picked=view.selected.get(p.id);
    check.checked=Boolean(picked);
    stage.disabled = ownership.disabled = !picked;
    stage.value=picked?.stage||'';ownership.value=picked?.ownership||'';
    function preserveChoice() {
      if (check.checked && !view.selected.has(p.id) && view.selected.size>=24) {
        check.checked=false;
        $('project-status').textContent='24 projects already selected. Remove a selection before adding another.';
        return;
      }
      if (check.checked) view.selected.set(p.id,{id:p.id,name:p.name,at:p.at,stage:stage.value,ownership:ownership.value});
      else view.selected.delete(p.id);
      stage.disabled = ownership.disabled = !check.checked;
      invalidateCandidate();
      updatePicked(view);
    }
    check.addEventListener('change',preserveChoice);
    for (const input of [stage,ownership]) input.addEventListener('change',preserveChoice);
    const controls = document.createElement('p');controls.append(stage,' ',ownership);
    const identity = document.createElement('details');
    const idText = element('code','');
    identity.append(element('summary','Show source identifier'),idText);
    identity.addEventListener('toggle',()=>{idText.textContent=identity.open?p.id:'';});
    row.append(selection,controls,identity);
    return row;
  }));
  updatePicked(view);
}
async function listProjects(query='') {
  if (!reviewedFile || reviewedFile !== $('backup').files[0]) return;
  const term=new TextEncoder().encode(query);
  if (term.length>512 || /[\u0000-\u001f\u007f-\u009f]/.test(query)) {
    $('project-status').textContent='Use a shorter, single-line title search.';return;
  }
  projectJob?.abort();
  const file = reviewedFile, current = projectJob = new AbortController();
  const prev=projectSelection;
  const head=new Uint8Array([term.length>>8,term.length&255]);
  const option=query?'projects-search=1':'projects=1';
  const body=query?new Blob([head,term,file]):file;
  $('load-projects').disabled = $('search-projects').disabled = true;
  $('project-status').textContent = query?'Searching all eligible projects in this backup…':'Looking for live workspace projects in the selected backup…';
  try {
    const response = await fetch('/api/migration/constellation/review?'+option,{
      method:'POST', headers:{'Content-Type':'application/octet-stream','X-Atlas-Request':'local-ui'},
      body, signal:current.signal, redirect:'error', cache:'no-store'
    });
    if (current !== projectJob) return;
    if (!response.ok) {
      void response.body?.cancel().catch(()=>{});
      throw Error('Unable to list projects for this backup.');
    }
    // 128 IDs of up to 4,096 UTF-8 bytes even with worst-case JSON escape
    // overhead, plus 128 titles and row fields, fit inside this wire limit.
    const list = await readJson(response, 4 * 1024 * 1024);
    if (current !== projectJob || file !== $('backup').files[0]) return;
    if (!exactKeys(list,['schema','sourceSha256','eligible','notEligible','matches','projects']) ||
        list.schema !== 'athena-constellation-project-selection-v1' || !hash(list.sourceSha256) ||
        !nonnegative(list.eligible) || !nonnegative(list.notEligible) || !nonnegative(list.matches) ||
        list.matches>list.eligible || !Array.isArray(list.projects) ||
        list.projects.length !== Math.min(list.matches,128) ||
        list.projects.some(p=>!exactKeys(p,['id','name','at']) || typeof p.id!=='string' || !p.id.trim() ||
          p.id.length>4096 || typeof p.name!=='string' || !p.name.trim() || p.name.length>200 ||
          /[\u0000-\u001f\u007f-\u009f]/.test(p.name) || !nonnegative(p.at) || p.at===0) ||
        new Set(list.projects.map(p=>p.id)).size!==list.projects.length)
      throw Error('Local project list could not be verified.');

    if(prev && prev.sourceSha256!==list.sourceSha256){
      clearProjectSelection();
      $('project-status').textContent='The backup changed. Review it again before making a new selection.';
      return;
    }
    projectSelection = {file,sourceSha256:list.sourceSha256,projects:list.projects,selected:prev?.selected||new Map()};
    invalidateCandidate();
    renderProjectRows(projectSelection);
    $('project-search').hidden = !list.eligible;
    $('project-recipe').hidden = !list.eligible;
    $('project-status').textContent = query
      ? `${list.projects.length} of ${list.matches} matching projects shown. ${list.eligible} eligible total. ${projectSelection.selected.size} selected.`
      : `${list.projects.length} of ${list.eligible} eligible projects shown. ${list.notEligible} records are not eligible.`+
         (list.projects.length<list.eligible?' Search by title to find projects beyond this first list.':'');
  } catch {
    if (current===projectJob) $('project-status').textContent = 'Project list refused or unavailable. No selection was changed.';
  } finally {
    if (current===projectJob) {projectJob=undefined;$('load-projects').disabled=$('search-projects').disabled=false;}
  }
}
$('load-projects').addEventListener('click', () => {$('project-query').value='';void listProjects();});
$('project-search').addEventListener('submit',event=>{event.preventDefault();void listProjects($('project-query').value.trim());});
$('clear-projects').addEventListener('click',()=>{
  clearProjectSelection();
  $('project-status').textContent='Project selection cleared. Nothing was imported.';
  $('load-projects').focus();
});
for (const id of ['project-destination','project-namespace']) $(id).addEventListener('input',()=>{
  invalidateCandidate();
});
function setCandidateBusy(busy) {
  $('save-recipe').disabled=$('build-candidate').disabled=busy;
  $('cancel-preparation').hidden=!busy;
}
function invalidateCandidate() {
  recipeGeneration++;candidateJob?.abort();candidateJob=undefined;
  preparationButton=undefined;
  setCandidateBusy(false);
}
$('cancel-preparation').addEventListener('click',()=>{
  if ($('cancel-preparation').hidden) return;
  const returnTo=preparationButton;
  invalidateCandidate();
  $('project-status').textContent='Preparation canceled. Your selections are kept. Nothing was saved or imported.';
  returnTo?.focus();
});
function stageFrame(file, recipe, destination) {
  const header=new Uint8Array(16), view=new DataView(header.buffer);
  header.set([65,67,80,49]); // ACP1; lengths below are big endian.
  [file.size,recipe.byteLength,destination.byteLength].forEach((n,i)=>view.setUint32(4*(i+1),n));
  return new Blob([header,file,recipe,destination],{type:'application/octet-stream'});
}
async function verifySelectedCandidate(parsed, pinKey, destinationHash, namespace, reviewed) {
  const pin=parsed[pinKey];
  if (!exactKeys(parsed,['schema','entries',pinKey]) ||
      !exactKeys(pin,['schema','destinationSha256']) || pin.schema!==1 ||
      pin.destinationSha256!==destinationHash || parsed.entries.length!==reviewed.length) {
    throw Error('Unexpected candidate');
  }
  const empty=['goal','next','blockers','decisions','resources','source','version','release'];
  const encoder=new TextEncoder();
  for (const [index,choice] of reviewed.entries()) {
    // Match the native staging rule without exporting the original project ID.
    const bytes=await crypto.subtle.digest('SHA-256',encoder.encode(namespace+'\0'+choice.id));
    const id='constellation-v7-'+Array.from(new Uint8Array(bytes),byte=>byte.toString(16).padStart(2,'0')).join('');
    const row=parsed.entries[index];
    if (!exactKeys(row,['id','archived','revisions']) || row.id!==id ||
        row.archived!==false || row.revisions.length!==1) throw Error('Unexpected candidate project');
    const revision=row.revisions[0];
    if (!exactKeys(revision,['name','ownership','stage','at',...empty]) ||
        revision.name!==choice.name || revision.ownership!==choice.ownership ||
        revision.stage!==choice.stage || revision.at!==choice.at ||
        empty.some(key=>revision[key]!=='')) throw Error('Unexpected candidate revision');
  }
}
$('project-recipe').addEventListener('submit',async event=>{
  event.preventDefault();
  const input = projectSelection, file = $('project-destination').files[0], namespace = $('project-namespace').value;
  if (!input || input.file!==$('backup').files[0]) return;
  const reviewed = [...input.selected.values()];
  const selected = reviewed.map(({id,stage,ownership})=>({id,stage,ownership}));
  if (!selected.length || selected.length>24 || selected.some(p=>!stages.includes(p.stage)||!ownershipTypes.includes(p.ownership))){
    $('project-status').textContent='Select 1–24 rows and explicitly set stage and ownership for each.';
    return;
  }
  if (!file || !file.size || file.size>limit || !/^[a-zA-Z0-9_-]{1,64}$/.test(namespace)) {
    $('project-status').textContent='Choose a current Projects export and a stable workspace label.';
    return;
  }
  const build = event.submitter === $('build-candidate');
  const generation = ++recipeGeneration;
  preparationButton=event.submitter || $('save-recipe');
  setCandidateBusy(true);
  $('cancel-preparation').focus();
  $('project-status').textContent = 'Checking the destination export in this browser…';
  try {
    const bytes = new Uint8Array(await file.arrayBuffer());
    const {parseBackup, STAGED_PROJECTS_KEY} = await import('/workspaces/projects/import.mjs');
    const roster = parseBackup(bytes);
    if (Object.hasOwn(roster,STAGED_PROJECTS_KEY) || roster.entries.length+selected.length>100)
      throw Error('Not a current destination export');
    const digest = await crypto.subtle.digest('SHA-256',bytes);
    if (generation!==recipeGeneration || input!==projectSelection || file!==$('project-destination').files[0]) return;
    const destinationSha256 = Array.from(new Uint8Array(digest),b=>b.toString(16).padStart(2,'0')).join('');
    const payload = new TextEncoder().encode(JSON.stringify({schema:1,sourceSha256:input.sourceSha256,destinationSha256,namespace,selected},null,2)+'\n');
    if (payload.length > 32*1024) throw Error('Recipe size limit');
    let download=payload, filename='athena-constellation-staging-recipe.json';
    if (build) {
      const controller=candidateJob=new AbortController();
      $('project-status').textContent='Checking selected projects in your local Athena process…';
      const response=await fetch('/api/migration/constellation/review?project-candidate=1',{
        method:'POST',headers:{'Content-Type':'application/octet-stream','X-Atlas-Request':'local-ui'},
        body:stageFrame(input.file,payload,bytes),signal:controller.signal,cache:'no-store',redirect:'error'
      });
      if (generation!==recipeGeneration || input!==projectSelection) {
        void response.body?.cancel().catch(()=>{});
        return;
      }
      if (!response.ok) {
        void response.body?.cancel().catch(()=>{});
        throw Error('The local engine refused this candidate');
      }
      download = await readBoundedBody(response, 256 * 1024);
      if (generation!==recipeGeneration || input!==projectSelection) return;
      const parsed=parseBackup(download);
      await verifySelectedCandidate(parsed,STAGED_PROJECTS_KEY,destinationSha256,namespace,reviewed);
      filename = 'athena-constellation-project-candidate.json';
    }
    if (generation!==recipeGeneration || input!==projectSelection) return;
    const link=document.createElement('a');
    const href=URL.createObjectURL(new Blob([download],{type:'application/json'}));
    link.href=href;
    link.download=filename;
    link.click();
    setTimeout(()=>URL.revokeObjectURL(href),1000);
    $('project-status').textContent = build
      ? `Candidate download requested for ${selected.length} project(s). Nothing was imported. Review it using Athena Projects’ Import backup.`
      : `Recipe download requested for ${selected.length} selected project(s). Open it only in your local staging command.`;
  } catch {
    if (generation===recipeGeneration) $('project-status').textContent=build?'Candidate not saved. Verify the selected source and destination before trying again.':'Recipe not saved. Check the destination backup and the selection size.';
  } finally {
    if (generation===recipeGeneration) {
      const returnTo=document.activeElement===$('cancel-preparation')?preparationButton:undefined;
      candidateJob=preparationButton=undefined;
      setCandidateBusy(false);
      returnTo?.focus();
    }
  }
});
