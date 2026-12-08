// Actual isolated Chromium against the extracted native Lab, not the public site.
import assert from 'node:assert/strict';
import {spawn, spawnSync} from 'node:child_process';
import {createHash} from 'node:crypto';
import {mkdtempSync, readFileSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import path from 'node:path';
import {setTimeout as delay} from 'node:timers/promises';
import {gzipSync} from 'node:zlib';
import {chromium} from 'playwright';

const root=path.resolve(process.argv[2]);
const manifest=JSON.parse(readFileSync(path.join(root,'native-package.json'),'utf8'));
const work=mkdtempSync(path.join(tmpdir(),'athena-local-review '));
const origin='http://127.0.0.1:41379';
const program=spawn(path.join(root,manifest.engine),['serve-athena',path.join(work,'journal.sqlite'),path.join(root,'runtime')],
  {cwd:work,stdio:'ignore',windowsHide:true});
const exited=new Promise(resolve=>{program.once('exit',resolve);program.once('error',resolve);});
const marker='synthetic-private-value';
const markerName='private-filename';
const gzip=gzipSync;
const hash=input=>createHash('sha256').update(input).digest('hex');
const data=Object.fromEntries('providers projects chats turns turnRevisions outputSnapshots files knowledgeItems knowledgeSources projectContinuity events checkpoints syncReceipts catalogRuns'.split(' ').map(k=>[k,[]]));
Object.assign(data,{schema:'project-constellation',schemaVersion:7,summary:{events:12001,checkpoints:0},meta:{name:marker}});
data.events=Array.from({length:12000},()=>({})); // deliberately above normal 4 KiB local API cap
const plain=Buffer.from(JSON.stringify(data)), zipped=gzip(plain);
let browser;
try {
  for(let ready=false,i=0;!ready;i++){
    if(i>=100 || program.exitCode!==null || program.pid===undefined) throw Error('Extracted native reviewer did not start');
    try{ready=(await fetch(origin+'/api/runtime')).ok;}catch{}
    if(!ready)await delay(100);
  }
  const endpoint=origin+'/api/migration/constellation/review';
  const headers={'Content-Type':'application/octet-stream','Origin':origin,'X-Atlas-Request':'local-ui'};
  for(const [init,status] of [
    [{method:'POST',body:plain},403],
    [{method:'POST',headers:{...headers,Origin:'https://not-local.invalid'},body:plain},403],
    [{method:'POST',headers:{...headers,'Content-Type':'text/plain'},body:plain},415],
    [{method:'POST',headers:{...headers,'Content-Encoding':'gzip'},body:zipped},415],
    [{method:'POST',headers,body:Buffer.alloc(16*1024*1024+1)},413],
  ]) {
    const response=await fetch(endpoint,init);assert.equal(response.status,status);await response.arrayBuffer();
  }
  browser=await chromium.launch({headless:true,executablePath:process.env.CHROMIUM_PATH||undefined});
  const context=await browser.newContext({viewport:{width:390,height:820}});
  const external=[], errors=[];
  await context.route('**/*',route=>{
    if(new URL(route.request().url()).origin!==origin){external.push(route.request().url());return route.abort();}
    return route.continue();
  });
  const page=await context.newPage();page.on('pageerror',e=>errors.push(e.message));
  await page.goto(origin+'/migration');
  await page.getByRole('link',{name:'Review a saved Constellation export'}).click();
  await page.getByRole('heading',{name:'Review a Constellation export'}).waitFor();
  const choose=(name,buffer)=>page.getByLabel('Constellation backup',{exact:true}).setInputFiles({name,mimeType:'application/octet-stream',buffer});
  const start=()=>page.getByRole('button',{name:'Review backup',exact:true}).click();
  const honestResponse=await fetch(endpoint,{method:'POST',headers,body:plain});
  assert.equal(honestResponse.status,200);
  const honestReceipt=await honestResponse.json();
  for (const corrupt of [
    {...honestReceipt, references:null},
    {...honestReceipt, privateNote:marker},
    {...honestReceipt, privateNote:' '.repeat(32768)},
    {...honestReceipt, exact_input_sha256:'a'.repeat(64)},
  ]) {
    await page.route('**/api/migration/constellation/review',route=>route.fulfill({json:corrupt}));
    await choose(markerName+'.json',plain);
    await start();
    await page.getByText('The local review returned an unsupported receipt. No review or staging was opened.',{exact:true}).waitFor({timeout:3500}).catch(async error=>{
      throw Error(`Receipt not refused: ${await page.locator('#status').textContent()}; staging visible: ${await page.locator('#project-selector').isVisible()}`,{cause:error});
    });
    assert.equal(await page.locator('#project-selector').isVisible(),false);
    assert.equal(await page.getByRole('button',{name:'Save count-only receipt',exact:true}).isVisible(),false);
    await page.unroute('**/api/migration/constellation/review');
  }
  const refuseOpenStream = (path,bytes,status) => page.evaluate(({path,bytes,status}) => {
    const original=window.fetch.bind(window);
    delete document.documentElement.dataset.reviewStreamCanceled;
    window.fetch=(url,options) => String(url)===path ?
      Promise.resolve(new Response(new ReadableStream({
        start(controller) { controller.enqueue(new Uint8Array(bytes)); },
        cancel() { document.documentElement.dataset.reviewStreamCanceled='yes'; }
      }),{status,headers:{'Content-Type':'application/json'}})) : original(url,options);
    window.restoreReviewResponse=()=>{window.fetch=original;};
  },{path,bytes,status});
  await refuseOpenStream('/api/migration/constellation/review',1025,422);
  await choose(markerName+'.json',plain);
  await start();
  await page.getByText('The local engine refused this backup. The selected file was not changed.',{exact:true}).waitFor({timeout:3500});
  assert.equal(await page.locator('html').getAttribute('data-review-stream-canceled'),'yes');
  assert.equal(await page.getByRole('button',{name:'Review backup',exact:true}).isEnabled(),true);
  assert.equal(await page.locator('#backup').evaluate(node=>node.files.length),1);
  await page.evaluate(()=>window.restoreReviewResponse());

  await choose(markerName+'.json',plain);
  await start();
  await page.getByText('Review complete. No data was imported.',{exact:true}).waitFor();
  assert.equal(await page.locator('main').evaluate(e=>e.scrollWidth <= document.documentElement.clientWidth),true);
  await page.getByLabel('Show only collections that need review',{exact:true}).check();
  await page.getByText('Known omissions: 1',{exact:true}).waitFor();
  assert.equal(await page.getByRole('heading',{name:'Chats',exact:true}).count(),0);
  const save=async()=>{
    const [d]=await Promise.all([page.waitForEvent('download'),page.getByRole('button',{name:'Save count-only receipt',exact:true}).click()]);
    const content=readFileSync(await d.path(),'utf8');
    assert(!content.includes(marker)&&!content.includes(markerName));
    return JSON.parse(content);
  };
  let report=await save();
  assert.equal(report.exact_input_sha256,undefined);assert.equal(report.selected_gzip_sha256,undefined);
  assert.equal(report.slices.find(x=>x.kind==='events').retained,12000);
  await page.getByText('Compare with a saved count-only receipt',{exact:true}).click();
  const oldReport = structuredClone(report);
  oldReport.slices.find(x=>x.kind==='events').omitted=0;
  oldReport.slices.find(x=>x.kind==='groups').retained=0;
  const compare = async value => {
    await page.getByLabel('Earlier Athena receipt',{exact:true}).setInputFiles({
      name:'private-receipt.json',mimeType:'application/json',
      buffer:Buffer.from(typeof value==='string'?value:JSON.stringify(value,null,2)+'\n')
    });
    await page.getByRole('button',{name:'Compare receipts',exact:true}).click();
  };
  await compare(oldReport);
  await page.getByText('Events / Omitted: 0 → 1',{exact:true}).waitFor();
  await page.getByText('Groups / Retained: 0 → Not recorded',{exact:true}).waitFor();
  await compare(report);
  await page.getByText('No reported counts or limits changed. No shared fingerprints to compare.',{exact:true}).waitFor();
  await compare({...report,fileName:markerName});
  await page.getByText(/Receipt refused/).waitFor();
  assert.equal(await page.locator('#differences li').count(),0);
  await compare(JSON.stringify(report,null,2).replace('"source_schema": 7','"source_schema": 9,\n  "source_schema": 7'));
  await page.getByText(/Receipt refused/).waitFor();
  await page.setViewportSize({width:1440,height:900});
  await choose(markerName+'.gz',zipped);
  await page.getByLabel('Include SHA-256 fingerprints',{exact:true}).check();
  await start();
  await page.getByText('Review complete. No data was imported.',{exact:true}).waitFor();
  report=await save();
  assert.equal(report.exact_input_sha256,hash(plain));assert.equal(report.selected_gzip_sha256,hash(zipped));
  await compare(report);
  await page.getByText('No reported counts or limits changed. Decoded JSON fingerprints match. Selected gzip fingerprints match.',{exact:true}).waitFor();
  await compare({...report,exact_input_sha256:'f'.repeat(64)});
  await page.getByText('No reported counts or limits changed. Decoded JSON fingerprints differ. Selected gzip fingerprints match.',{exact:true}).waitFor();

  await choose(markerName+'.gz',Buffer.concat([zipped,zipped]));await start();
  await page.getByText('Gzip export contains trailing bytes or multiple members',{exact:true}).waitFor();
  assert(!(await page.getByRole('button',{name:'Save count-only receipt',exact:true}).isVisible()));
  // The review-only filter must retain real Rust findings, not just absent or capped arrays.
  const lifecycle = Buffer.from(JSON.stringify({...data,
    groups:[{}, {deletedAt:1700000000000}],
    smartCollections:[{}, {deletedAt:'unrecognized-marker'}],
    integrityFindings:[{resolved:true}, {resolved:false}],
    summary:{...data.summary, groups:2, smartCollections:1, integrityFindings:1}
  }));
  await choose('synthetic-lifecycle.json',lifecycle);
  await start();
  await page.getByText('Review complete. No data was imported.',{exact:true}).waitFor();
  const attention = page.getByLabel('Show only collections that need review',{exact:true});
  assert(await attention.isChecked());
  const rows = page.locator('#collections article');
  const card = title => rows.filter({has:page.getByRole('heading',{name:title,exact:true})});
  await card('Groups').getByText('Open count differs: source reports 2; this export shows 1.',{exact:true}).waitFor();
  await card('Smart Collections').getByText('Unrecognized lifecycle records: 1. The open total cannot be verified.',{exact:true}).waitFor();
  assert.equal(await card('Integrity Findings').count(),0);
  assert.equal(await card('Chats').count(),0);
  await page.getByText('4 of 18 collections shown. 4 need review.',{exact:true}).waitFor();
  await attention.uncheck();
  await card('Integrity Findings').getByText('2 retained',{exact:true}).waitFor();
  assert.equal(await card('Integrity Findings').getByText(/Open count differs|Unrecognized lifecycle/).count(),0);
  assert.equal(await page.getByText('18 of 18 collections shown. 4 need review.',{exact:true}).count(),1);
  console.log('Constellation reviewer: mismatched and unrecognized lifecycle reports stay visible when filtered.');
  // Selection is opt-in. Only eligible workspace metadata reaches the local UI.
  const workspace=(id,name,extra={})=>({id,sourceType:'workspace',providerId:'',name,archived:false,updatedAt:1700000000001,notes:marker,...extra});
  const workspaceInput=gzip(Buffer.from(JSON.stringify({...data,projects:[
    workspace('workspace-a','Workspace example'),workspace('workspace-b','Workspace example'),
    workspace('mirror','hidden provider mirror',{providerId:'example',sourceType:'provider'}),
    workspace('deleted','hidden deleted',{deletedAt:1700000000002})
  ]})));
  const unavailableOrigin=await fetch(endpoint+'?projects=1',{method:'POST',headers:{...headers,Origin:'https://not-local.invalid'},body:workspaceInput});
  assert.equal(unavailableOrigin.status,403);
  const many = Array.from({length:129},(_,i)=>workspace('id-'+i,'Eligible '+i));
  const capped = await fetch(endpoint+'?projects=1',{method:'POST',headers,body:Buffer.from(JSON.stringify({...data,projects:many}))});
  assert.equal(capped.status,200);
  const list = await capped.json();
  assert.equal(list.eligible,129); assert.equal(list.projects.length,128);
  const duplicate = await fetch(endpoint+'?projects=1',{method:'POST',headers,body:Buffer.from(JSON.stringify({...data,projects:[many[0],many[0]]}))});
  assert.equal(duplicate.status,422);
  assert(!JSON.stringify(await duplicate.json()).includes('id-0'));
  const beforeSave=await page.evaluate(()=>localStorage.getItem('athena-workspaces-v1'));
  await page.setViewportSize({width:390,height:820});
  await choose('workspace-source.gz',workspaceInput);
  await start();
  await page.getByText('Review complete. No data was imported.',{exact:true}).waitFor();
  assert.equal(await page.getByText('1. Workspace example',{exact:true}).count(),0);
  await page.getByRole('button',{name:'Show eligible workspace projects',exact:true}).click();
  await page.getByText('2 of 2 eligible projects shown. 2 records are not eligible.',{exact:true}).waitFor();
  assert.equal(await page.getByText(/hidden provider mirror|hidden deleted|synthetic-private-value/).count(),0);
  assert.equal(await page.locator('#project-rows input:checked').count(),0);
  const space=await context.newPage();
  await space.goto(origin+'/#projects');
  const [dest]=await Promise.all([space.waitForEvent('download'),space.getByRole('button',{name:'Export projects',exact:true}).click()]);
  const roster=readFileSync(await dest.path());
  await page.getByLabel('Current Athena Projects export',{exact:true}).setInputFiles({name:'destination.json',mimeType:'application/json',buffer:roster});
  await page.getByLabel('Stable source workspace label').fill('stable-slot');
  const saveRecipe=page.getByRole('button',{name:'Save private staging recipe',exact:true});
  await saveRecipe.click();
  await page.getByText(/Select 1–24 rows/).waitFor();
  const secondWorkspace=page.getByRole('group',{name:'2. Workspace example',exact:true});
  assert.equal(await page.getByText('workspace-b',{exact:true}).count(),0);
  await secondWorkspace.getByText('Show source identifier',{exact:true}).click();
  await secondWorkspace.getByText('workspace-b',{exact:true}).waitFor();
  await secondWorkspace.getByText('Show source identifier',{exact:true}).click();
  await secondWorkspace.getByText('workspace-b',{exact:true}).waitFor({state:'detached'});
  await secondWorkspace.getByRole('checkbox').check();
  await page.getByLabel('Stage for project 2',{exact:true}).selectOption('research');
  await page.getByLabel('Ownership for project 2',{exact:true}).selectOption('followed');
  const [recipe]=await Promise.all([page.waitForEvent('download'),saveRecipe.click()]);
  const recipeBytes=readFileSync(await recipe.path());
  assert.deepEqual(JSON.parse(recipeBytes),{schema:1,sourceSha256:hash(workspaceInput),destinationSha256:hash(roster),namespace:'stable-slot',selected:[{id:'workspace-b',stage:'research',ownership:'followed'}]});
  assert.equal(await page.evaluate(()=>localStorage.getItem('athena-workspaces-v1')),beforeSave);
  const [src,plan,dst,candidate]=['source.gz','plan.json','roster.json','candidate.json'].map(n=>path.join(work,n));
  writeFileSync(src,workspaceInput);writeFileSync(plan,recipeBytes);writeFileSync(dst,roster);
  const run=spawnSync(path.join(root,manifest.engine),['stage-constellation-projects',src,plan,dst,candidate],{cwd:work,encoding:'utf8',windowsHide:true,timeout:15000});
  assert.equal(run.status,0,run.stderr);
  const staged=readFileSync(candidate);
  assert(!staged.includes(marker));
  const candidateRoute=endpoint+'?project-candidate=1';
  for(const [rpcHeaders,status] of [[{...headers,Origin:'https://not-local.invalid'},403],[headers,422]]) {
    const denied=await fetch(candidateRoute,{method:'POST',headers:rpcHeaders,body:Buffer.from('not a frame')});
    assert.equal(denied.status,status);
  }
  const buildCandidate=page.getByRole('button',{name:'Build local import candidate',exact:true});
  // The loopback service can exceed the cap before finishing the response.
  await page.evaluate(() => {
    const originalFetch = window.fetch;
    window.fetch = (url, init) => {
      if (!String(url).endsWith('?project-candidate=1')) return originalFetch(url, init);
      window.fetch = originalFetch;
      return Promise.resolve(new Response(new ReadableStream({
        start(controller) {
          controller.enqueue(new Uint8Array(256 * 1024));
          controller.enqueue(new Uint8Array(1));
        },
        cancel() { document.documentElement.dataset.oversizeCanceled = 'yes'; }
      }), {headers:{'Content-Type':'application/json'}}));
    };
  });
  let unexpected=0;
  const countDownload=()=>unexpected++;
  page.on('download',countDownload);
  await buildCandidate.click();
  await page.getByText('Candidate not saved. Verify the selected source and destination before trying again.',{exact:true})
    .waitFor({timeout:3500});
  assert.equal(await page.locator('html').getAttribute('data-oversize-canceled'),'yes');
  assert.equal(await buildCandidate.isEnabled(),true);
  assert.equal(await secondWorkspace.getByRole('checkbox').isChecked(),true);
  assert.equal(unexpected,0,'An oversized candidate must not reach downloads');
  for (const mutation of ['stage','ownership','name','at','id','extra']) {
    const wrong=JSON.parse(staged.toString('utf8'));
    const row=wrong.entries[0], revision=row.revisions[0];
    if(mutation==='stage')revision.stage='released';
    if(mutation==='ownership')revision.ownership=revision.ownership==='own'?'followed':'own';
    if(mutation==='name')revision.name='Different project';
    if(mutation==='at')revision.at++;
    if(mutation==='id')row.id='constellation-v7-'+'0'.repeat(64);
    if(mutation==='extra')revision.goal='unexpected data';
    await page.evaluate(json=>{
      const originalFetch=window.fetch;
      window.fetch=(url,init)=>{
        if(!String(url).endsWith('?project-candidate=1'))return originalFetch(url,init);
        window.fetch=originalFetch;
        return Promise.resolve(new Response(json,{headers:{'Content-Type':'application/json'}}));
      };
    },JSON.stringify(wrong));
    await buildCandidate.click();
    await page.getByText('Candidate not saved. Verify the selected source and destination before trying again.',{exact:true})
      .waitFor({timeout:3500});
    assert.equal(unexpected,0,'A candidate that differs from the exact selection must not reach downloads: '+mutation);
    assert.equal(await secondWorkspace.getByRole('checkbox').isChecked(),true);
  }
  console.log('Constellation candidate: same-count wrong identities, labels, time, choices and mixed content refused.');
  // Keep the request pending at the browser boundary and deliver even a valid
  // response after AbortSignal, modeling a local producer with an in-flight reply.
  await page.evaluate(json=>{
    const originalFetch=window.fetch;
    window.fetch=(url,init)=>{
      if(!String(url).endsWith('?project-candidate=1'))return originalFetch(url,init);
      window.fetch=originalFetch;
      document.documentElement.dataset.cancelFixture='started';
      init.signal.addEventListener('abort',()=>{
        document.documentElement.dataset.cancelFixture='aborted';
      },{once:true});
      return new Promise(resolve=>{
        window.resolveCanceledFixture=()=>resolve(new Response(json,{headers:{'Content-Type':'application/json'}}));
      });
    };
  },staged.toString('utf8'));
  await buildCandidate.click();
  await page.waitForFunction(()=>document.documentElement.dataset.cancelFixture==='started');
  const cancelPreparation=page.getByRole('button',{name:'Cancel preparation',exact:true});
  assert.equal(await cancelPreparation.evaluate(node=>document.activeElement===node),true);
  await page.keyboard.press('Enter');
  await page.getByText('Preparation canceled. Your selections are kept. Nothing was saved or imported.',{exact:true}).waitFor();
  assert.equal(await page.locator('html').getAttribute('data-cancel-fixture'),'aborted');
  await page.evaluate(()=>window.resolveCanceledFixture());
  await delay(100);
  assert.equal(unexpected,0,'A valid response delivered after cancellation must not reach downloads');
  assert.equal(await secondWorkspace.getByRole('checkbox').isChecked(),true);
  assert.equal(await buildCandidate.evaluate(node=>document.activeElement===node),true);
  assert.equal(await page.evaluate(()=>localStorage.getItem('athena-workspaces-v1')),beforeSave);
  console.log('Constellation candidate: cancellation aborts, keeps selection and ignores a late valid result.');
  page.off('download',countDownload);
  const [direct]=await Promise.all([page.waitForEvent('download'),buildCandidate.click()]);
  const directBytes=readFileSync(await direct.path());
  assert.deepEqual(directBytes,staged,'The local browser endpoint must preserve exact native CLI output');
  assert.equal(await page.evaluate(()=>localStorage.getItem('athena-workspaces-v1')),beforeSave);
  await space.getByLabel('Import backup',{exact:true}).setInputFiles({name:'candidate.json',mimeType:'application/json',buffer:directBytes});
  await space.getByText(/Staged Constellation destination verified/).waitFor();
  await space.getByRole('button',{name:'Import reviewed projects',exact:true}).click();
  await space.getByRole('button',{name:'Open Workspace example',exact:true}).waitFor();
  assert.equal(JSON.parse(await space.evaluate(()=>localStorage.getItem('athena-workspaces-v1'))).workspaces.projects.entries.length,1);
  await page.getByRole('button',{name:'Clear project selection',exact:true}).click();
  await page.getByText('Project selection cleared. Nothing was imported.',{exact:true}).waitFor();
  assert.equal(await page.locator('#project-rows fieldset').count(),0);
  await page.getByRole('button',{name:'Show eligible workspace projects',exact:true}).click();
  await page.getByText('2 of 2 eligible projects shown. 2 records are not eligible.',{exact:true}).waitFor();
  await choose('different.gz',zipped);
  assert.equal(await page.locator('#project-rows fieldset').count(),0);
  assert.equal(await page.getByRole('button',{name:'Save private staging recipe',exact:true}).isVisible(),false);
  // The native query must see beyond the first page, while maintaining exact-ID selections.
  const late=Array.from({length:140},(_,i)=>workspace('late-'+i,[137,139].includes(i)?'Outer Reach':'Ordinary '+i));
  late.push(workspace('unaccepted-mirror','Outer Reach',{providerId:'example',sourceType:'provider'}));
  const lateGzip=gzip(Buffer.from(JSON.stringify({...data,projects:late})));
  await choose('late.gz',lateGzip);
  await start();
  await page.getByText('Review complete. No data was imported.',{exact:true}).waitFor();
  await page.getByRole('button',{name:'Show eligible workspace projects',exact:true}).click();
  await page.getByText(/128 of 140 eligible projects shown/).waitFor();
  assert.equal(await page.getByRole('group',{name:/Outer Reach/}).count(),0);
  const query=page.getByRole('searchbox',{name:'Search all eligible titles',exact:true});
  const search=async term=>{await query.fill(term);await query.press('Enter');};
  await search('oUTeR reAcH');
  await page.getByText('2 of 2 matching projects shown. 140 eligible total. 0 selected.',{exact:true}).waitFor();
  await page.getByRole('group',{name:'2. Outer Reach',exact:true}).getByRole('checkbox').check();
  await page.getByLabel('Stage for project 2',{exact:true}).selectOption('testing');
  await page.getByLabel('Ownership for project 2',{exact:true}).selectOption('own');
  await search('Ordinary 23');
  await page.getByText('1 of 1 matching projects shown. 140 eligible total. 1 selected.',{exact:true}).waitFor();
  await page.getByRole('group',{name:'1. Ordinary 23',exact:true}).getByRole('checkbox').check();
  await page.getByLabel('Stage for project 1',{exact:true}).selectOption('idea');
  await page.getByLabel('Ownership for project 1',{exact:true}).selectOption('followed');
  await search('nothing matches this');
  await page.getByText('0 of 0 matching projects shown. 140 eligible total. 2 selected.',{exact:true}).waitFor();
  await page.getByText('Review selected projects (2)',{exact:true}).click();
  await page.getByText('Outer Reach · testing · own',{exact:false}).waitFor();
  await page.getByLabel('Current Athena Projects export',{exact:true}).setInputFiles({name:'roster.json',mimeType:'application/json',buffer:roster});
  await page.getByLabel('Stable source workspace label').fill('search-fixture');
  const [searchedRecipe]=await Promise.all([page.waitForEvent('download'),saveRecipe.click()]);
  assert.deepEqual(JSON.parse(readFileSync(await searchedRecipe.path())).selected,[
    {id:'late-139',stage:'testing',ownership:'own'},{id:'late-23',stage:'idea',ownership:'followed'}]);
  const listPath='/api/migration/constellation/review?projects-search=1';
  await refuseOpenStream(listPath,4*1024*1024+1,200);
  await search('Ordinary');
  await page.getByText('Project list refused or unavailable. No selection was changed.',{exact:true}).waitFor({timeout:3500});
  assert.equal(await page.locator('html').getAttribute('data-review-stream-canceled'),'yes');
  assert.equal(await page.getByText('Review selected projects (2)',{exact:true}).count(),1);
  await page.evaluate(()=>window.restoreReviewResponse());
  await page.route('**'+listPath,route=>route.fulfill({json:{
    schema:'athena-constellation-project-selection-v1',sourceSha256:hash(lateGzip),eligible:140,notEligible:0,matches:2,
    projects:[{id:'repeat',name:'First',at:1},{id:'repeat',name:'Second',at:1}]
  }}));
  await search('Ordinary');
  await page.getByText('Project list refused or unavailable. No selection was changed.',{exact:true}).waitFor({timeout:3500});
  assert.equal(await page.getByText('Review selected projects (2)',{exact:true}).count(),1);
  await page.unroute('**'+listPath);
  console.log('Constellation reviewer: bounded error and project streams; exact project rows and retained selection verified.');

  await search('Ordinary');
  await page.getByText('128 of 138 matching projects shown. 140 eligible total. 2 selected.',{exact:true}).waitFor();
  const visibleChecks=page.locator('#project-rows input[type=checkbox]');
  for(let i=0;i<22;i++)await visibleChecks.nth(i).check();
  await page.getByText('Review selected projects (24)',{exact:true}).waitFor();
  await search('Outer Reach');
  await page.getByText('2 of 2 matching projects shown. 140 eligible total. 24 selected.',{exact:true}).waitFor();
  const lateMatch=page.getByRole('group',{name:'1. Outer Reach',exact:true}).getByRole('checkbox');
  await lateMatch.press('Space');
  await page.getByText(/24 projects already selected/).waitFor();
  assert.equal(await lateMatch.isChecked(),false);
  await page.getByRole('button',{name:'Remove selected Outer Reach · late-139',exact:true}).click();
  await page.getByText('Review selected projects (23)',{exact:true}).waitFor();
  await page.getByRole('group',{name:'1. Outer Reach',exact:true}).getByRole('checkbox').check();
  assert.equal(await page.getByLabel('Stage for project 1',{exact:true}).inputValue(),'');
  await choose('changed.gz',workspaceInput);
  assert.equal(await page.locator('#picked-rows li').count(),0);
  assert.equal(await query.isVisible(),false);
  await space.close();
  assert.deepEqual(external,[]);assert.deepEqual(errors,[]);
  console.log('PASS actual extracted native browser: local navigation, precise bounded JSON/gzip, refused origins, private receipt, filtering, private recipe creation, native staging, exact reviewed import, whole-export title search and cross-search selection, and no outside requests.');
} finally {
  await browser?.close();
  program.kill();await exited;
  rmSync(work,{recursive:true,force:true,maxRetries:5,retryDelay:100});
}
