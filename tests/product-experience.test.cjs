'use strict';
const assert=require('node:assert/strict');
const test=require('node:test');
const {validate,keys}=require('../scripts/check-product-experience.cjs');
const blank=require('../guidance/templates/FIVE_PRODUCT_EXPERIENCE_RECEIPT.json');
const clone=()=>JSON.parse(JSON.stringify(blank));
const allPass=()=>{
  const r=clone();for(const key of keys)r.pillars[key]={status:'passed',check:'Run an accepted real workflow',evidence:['proof/run.log']};
  Object.assign(r.pillars.instantAccess,{firstAction:'Contact link',steps:1,comparison:'Same supported tasks and next frame'});return r;
};
test('five checks are separate and required',()=>{
  for(const key of keys){const r=allPass();delete r.pillars[key];assert(validate(r,true).some(e=>e.startsWith(key+':')));}
});
test('a blocked example is a review, never a release',()=>{
  assert.deepEqual(validate(clone()),[]);assert.equal(validate(clone(),true).length,5);
});
test('each claimed pass needs evidence',()=>{
  const r=allPass();assert.deepEqual(validate(r,true),[]);
  for(const key of keys){const changed=allPass();changed.pillars[key].evidence=[];assert(validate(changed,true).some(e=>e.startsWith(key+':')));}
});
test('instant access needs path and performance evidence rather than just layout',()=>{
  const r=allPass();delete r.pillars.instantAccess.steps;assert(validate(r,true).some(e=>e.includes('step count')));
});
test('no blanket waivers or mislabeled pillar',()=>{
  const r=allPass();for(const key of keys)r.pillars[key]={status:'not-applicable',check:'Verify a local path',reason:'A deliberate fixture exemption'};
  r.pillars.help=true;assert.equal(validate(r,true).length,2);
});
