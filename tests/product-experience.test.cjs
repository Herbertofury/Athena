'use strict';
const assert=require('node:assert/strict');
const test=require('node:test');
const {validate,keys}=require('../scripts/check-product-experience.cjs');
const blank=require('../guidance/templates/FIVE_PRODUCT_EXPERIENCE_RECEIPT.json');
const clone=()=>JSON.parse(JSON.stringify(blank));
const allPass=()=>{
  const r=clone();for(const key of keys)r.pillars[key]={status:'passed',check:'Run an accepted real workflow',evidence:['proof/run.log']};
  r.actionScope.actions=[{entry:'Export diagnostics',userNeed:'Keep the selected approved findings offline',outcome:'The chosen folder contains the exact report bytes',status:'passed',
    behaviorEvidence:['proof/report-bytes.log'],entryEvidence:['proof/desktop-click.log'],failureOrUnavailable:'Existing output requires separate review',
    failureEvidence:['proof/existing-output-unchanged.log']}];
  r.usefulnessPass={status:'passed',baseline:'Export currently needs a trip through settings',attempt:'Try direct export beside selected report',result:'Same output bytes in one step instead of three',decision:'kept-improvement',rationale:'Removes two steps without scope or accessibility loss',evidence:['proof/export-comparison.log']};
  Object.assign(r.pillars.instantAccess,{firstAction:'Contact link',steps:1,comparison:'Same supported tasks and next frame'});return r;
};
test('five checks are separate and required',()=>{
  for(const key of keys){const r=allPass();delete r.pillars[key];assert(validate(r,true).some(e=>e.startsWith(key+':')));}
});
test('a blocked example is a review, never a release',()=>{
  assert.deepEqual(validate(clone()),[]);assert.equal(validate(clone(),true).length,7);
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
  r.pillars.help=true;r.actionScope={disposition:'unchanged',reason:'No user action or outcome changed'};assert.equal(validate(r,true).length,3);
});

test('an app can no longer ship a legacy receipt or omit affected actions',()=>{
  const r=allPass();r.schemaVersion=1;delete r.actionScope;
  assert.deepEqual(validate(r),[]);
  assert.match(validate(r,true).join(' '),/historical receipt/);
  r.schemaVersion=2;
  assert.match(validate(r,true).join(' '),/list every changed action/);
});
test('working handler without entry or fallback evidence cannot pass',()=>{
  for(const field of ['behaviorEvidence','entryEvidence','failureOrUnavailable','failureEvidence']){
    const r=allPass();delete r.actionScope.actions[0][field];
    assert.match(validate(r,true).join(' '),/real user entry result and failure/);
  }
});
test('one blocked control blocks the release and declaring no actions needs a reason',()=>{
  const r=allPass();r.actionScope.actions.push(clone().actionScope.actions[0]);
  assert.deepEqual(validate(r),[]);assert.match(validate(r,true).join(' '),/do not ship/);
  r.actionScope={disposition:'unchanged'};assert.match(validate(r,true).join(' '),/explain why/);
  r.actionScope.reason='Copy editing did not change any controls or results';
  assert.deepEqual(validate(r,true),[]);
});
test('duplicate action entries and usefulness waiver are rejected',()=>{
  const r=allPass();r.actionScope.actions.push({...r.actionScope.actions[0],entry:' export DIAGNOSTICS '});
  r.pillars.usefulness={status:'not-applicable',check:'Check proof',reason:'Skipped in this example'};
  assert.match(validate(r,true).join(' '),/cannot waive/);
  assert.match(validate(r,true).join(' '),/entry is repeated/);
});

test('a working action without an actual usefulness attempt cannot close',()=>{
  const r=allPass();
  for(const field of ['baseline','attempt','result','rationale','evidence']){
    const changed=allPass();delete changed.usefulnessPass[field];
    assert.match(validate(changed,true).join(' '),/usefulnessPass: name the baseline/);
  }
  delete r.usefulnessPass;
  assert.match(validate(r,true).join(' '),/perform one real comparison/);
  r.schemaVersion=2;assert.deepEqual(validate(r),[]);
  assert.match(validate(r,true).join(' '),/historical receipt/);
});
test('the better existing route can win without forced feature growth',()=>{
  const r=allPass();r.usefulnessPass.decision='kept-baseline';
  r.usefulnessPass.result='Added shortcut made mobile search harder without reducing steps';
  r.usefulnessPass.rationale='Existing action already completes the same task with fewer competing controls';
  assert.deepEqual(validate(r,true),[]);
  r.usefulnessPass.decision='untested-idea';assert.match(validate(r,true).join(' '),/which tested outcome/);
});
test('blocked comparisons stay visible and must not close as accepted',()=>{
  const r=allPass();r.usefulnessPass=clone().usefulnessPass;
  assert.deepEqual(validate(r),[]);
  assert.match(validate(r,true).join(' '),/do not close as accepted/);
  delete r.usefulnessPass.next;
  assert.match(validate(r).join(' '),/exact next verification/);
});
