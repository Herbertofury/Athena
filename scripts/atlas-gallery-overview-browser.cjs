// Native Atlas browser fixtures. The test consumes only the packaged reference
// rows and the enclosing harness's already-completed synthetic Lab job.
const assert=require('node:assert/strict');
const fs=require('node:fs');
const path=require('node:path');
const {createHash}=require('node:crypto');
const sha=bytes=>createHash('sha256').update(bytes).digest('hex');

async function checkAtlasGalleryOverview({browser,origin,pkg,out,check}){
 const context=await browser.newContext({acceptDownloads:true,reducedMotion:'reduce',
  serviceWorkers:'block',viewport:{width:1120,height:840}});
 const outside=[],writes=[],pageErrors=[];
 await context.route('**/*',route=>{
  const request=route.request(),url=new URL(request.url());
  if(url.origin!==origin){outside.push(url.origin);return route.abort();}
  if(request.method()!=='GET'){writes.push([request.method(),url.pathname]);return route.abort();}
  return route.continue();
 });
 try{
  const page=await context.newPage();
  page.on('pageerror',error=>pageErrors.push(error.message));
  page.setDefaultTimeout(10000);
  await page.goto(origin+'/#media');
  const panel=page.locator('[data-gallery-comparison]'),file=panel.getByLabel('Saved project JSON',{exact:true});
  const compareButton=panel.getByRole('button',{name:'Compare gallery',exact:true}),status=panel.getByRole('status');
  await panel.waitFor();
  const reference=JSON.parse(fs.readFileSync(path.join(pkg,'workspaces/engineering/media/public-fixtures.json'),'utf8'));
  const card=reference.cards.find(row=>row.id==='modrinth:AANobbMI');
  assert.equal(card?.gallery.length,6,'Reviewed packaged gallery must contain its six ordered rows');
  const synthetic={id:card.id.split(':')[1],gallery:card.gallery.map(row=>({url:row.preview,raw_url:row.original})),
   omitted:'Synthetic-only field must not appear in a comparison receipt.'};
  async function compare(data,label){
   const buffer=Buffer.from(JSON.stringify(data));
   await file.setInputFiles({name:'synthetic-project.json',mimeType:'application/json',buffer});
   await compareButton.click();
   await status.filter({hasText:label}).waitFor();
   return buffer;
  }
  async function receipt(name){
   const downloading=page.waitForEvent('download');
   await panel.getByRole('button',{name:'Download comparison receipt',exact:true}).click();
   const dest=path.join(out,name);
   await (await downloading).saveAs(dest);
   return JSON.parse(fs.readFileSync(dest,'utf8'));
  }
  await check('Native gallery compares ordered pairs, exports only summary and retains the last comparison',async()=>{
   const matching=await compare(synthetic,/matching/),first=await receipt('atlas-gallery-matching.json');
   assert.equal(first.card_id,card.id);assert.equal(first.input_sha256,sha(matching));
   assert.equal(first.input_bytes,matching.length);assert.equal(first.result.status,'matching');
   assert.equal(first.result.actual_count,6);assert.equal(first.result.snapshot_count,6);
   assert.deepEqual(Object.keys(first).sort(),['card_id','input_bytes','input_sha256','result','schema_version','scope']);
   assert.equal(JSON.stringify(first).includes(synthetic.omitted),false);
   for(const row of synthetic.gallery)for(const url of Object.values(row))assert.equal(JSON.stringify(first).includes(url),false);
   const reversed=structuredClone(synthetic);reversed.gallery.reverse();
   const changed=await compare(reversed,/changed/),second=await receipt('atlas-gallery-changed.json');
   assert.equal(second.input_sha256,sha(changed));assert.equal(second.result.status,'changed');
   await compare({...synthetic,id:'MISSING1'},/Project identity mismatch/);
   await panel.getByRole('button',{name:'Show last completed comparison',exact:true}).click();
   await status.filter({hasText:/changed/}).waitFor();
   assert.deepEqual(await receipt('atlas-gallery-retained.json'),second);
  });
  await check('Native gallery labels a malformed array-valued URL unknown, never matching',async()=>{
   const invalid=structuredClone(synthetic);invalid.gallery[0].url=[invalid.gallery[0].url];
   await compare(invalid,/unknown/);
   assert.equal((await receipt('atlas-gallery-unknown.json')).result.status,'unknown');
  });
  await check('Native Lab Overview preserves its last-good card and recovers from malformed counts',async()=>{
   let malformed=false,received=0;
   const overviewRoute=origin+'/api/overview';
   const corruptCounts=async route=>{
    if(route.request().method()!=='GET'){writes.push([route.request().method(),'/api/overview']);return route.abort();}
    if(!malformed)return route.fallback();
    const response=await route.fetch({maxRedirects:0,timeout:5000}),data=await response.json();
    assert.equal(response.status(),200);
    data.counts={queued:'1',succeeded:0};
    received++;
    await route.fulfill({response,json:data});
   };
   await page.route(overviewRoute,corruptCounts);
   try{
    await page.goto(origin+'/#lab');
    const root=page.locator('.workspace-container'),connection=root.locator('#connection');
    await connection.filter({hasText:/Connected/}).waitFor();
    const completed=root.locator('#completed'),card=root.locator('#jobs article').first(),details=card.locator('details');
    assert.equal(await completed.textContent(),'1');
    await details.locator('summary').click();
    const text=await details.textContent();
    await card.evaluate(node=>{window.__atlasTestLastGoodCard=node;});
    const unchanged=async()=>{
     assert.equal(await completed.textContent(),'1');
     assert.equal(await card.evaluate(node=>node===window.__atlasTestLastGoodCard),true);
     assert.equal(await details.evaluate(node=>node.open),true);
     assert.equal(await details.textContent(),text);
    };
    malformed=true;
    await connection.filter({hasText:/Previous results remain visible/}).waitFor();
    assert.ok(received>=1);await unchanged();
    malformed=false;
    await connection.filter({hasText:/Connected/}).waitFor();
    await unchanged();
   }finally{await page.unroute(overviewRoute,corruptCounts);}
  });
  assert.deepEqual(outside,[],'Provider requests are forbidden in native Gallery/Overview acceptance');
  assert.deepEqual(writes,[],'Native Gallery/Overview scenarios are read-only');
  assert.deepEqual(pageErrors,[]);
 }finally{await context.close();}
}
module.exports={checkAtlasGalleryOverview};
