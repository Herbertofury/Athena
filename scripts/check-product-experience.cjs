'use strict';
const fs = require('node:fs');
const keys = ['usability','usefulness','interactability','helpfulness','instantAccess'];
const isText = v => typeof v === 'string' && v.trim().length >= 4;
const list = v => Array.isArray(v) && v.length > 0 && v.every(isText);
function validate(receipt,release=false) {
  const failures = [];
  const add=(key,msg)=>failures.push(`${key}: ${msg}`);
  if (!receipt || typeof receipt !== 'object' || ![1,2].includes(receipt.schemaVersion)) return ['schemaVersion: expected version 2 (version 1 is historical review only)'];
  if (receipt.schemaVersion===1 && release) add('schemaVersion','historical receipt; a new release requires version 2 action evidence');
  if (!isText(receipt.surface)) add('surface','name the exact surface under review');
  if (!list(receipt.entryPoints)) add('entryPoints','identify how users start');
  if (!list(receipt.journeys)) add('journeys','name at least one real user goal');
  const rows=receipt.pillars;
  if (!rows || typeof rows !== 'object' || Array.isArray(rows)) return [...failures,'pillars: all five named checks are required'];
  for (const key of Object.keys(rows)) if (!keys.includes(key)) add(key,'unknown pillar');
  for (const key of keys) {
    const item=rows[key];
    if (!item || !isText(item.check)) {add(key,'provide a specific check');continue;}
    if (item.status==='passed') {
      if (!list(item.evidence)) add(key,'a pass requires at least one evidence reference');
      if (key==='instantAccess' && (!isText(item.firstAction)||!Number.isInteger(item.steps)||item.steps<0||!isText(item.comparison))) add(key,'record first action, step count and a performance or equivalent-work comparison');
    } else if (item.status==='not-applicable') {
      if (!isText(item.reason)) add(key,'explain why this is not applicable');
    } else if (item.status==='blocked') {
      if (!isText(item.reason)||!isText(item.next)) add(key,'name the blocker and next verification');
      if (release) add(key,'applicable check is blocked');
    } else add(key,'status must be passed, blocked or not-applicable');
  }
  if (receipt.schemaVersion===2) {
    const scope=receipt.actionScope;
    if (scope?.disposition==='unchanged') {
      if (!isText(scope.reason)||Object.hasOwn(scope,'actions')) add('actionScope','explain why no user action or exposed workflow changed; do not combine dispositions');
    } else if (scope?.disposition==='changed' && Array.isArray(scope.actions) && scope.actions.length) {
      if (rows.usefulness?.status==='not-applicable') add('usefulness','a changed user workflow cannot waive proof of usefulness');
      const named=new Set();
      for(const [i,action] of scope.actions.entries()){
        const key='actionScope.actions['+i+']';
        if (!action || !isText(action.entry)||!isText(action.userNeed)||!isText(action.outcome)) {
          add(key,'name the exact entry, the user need and promised result');continue;
        }
        const normalized=action.entry.trim().toLowerCase();
        if(named.has(normalized)) add(key,'action entry is repeated');
        named.add(normalized);
        if (action.status==='passed') {
          if (!list(action.behaviorEvidence)||!list(action.entryEvidence)||!isText(action.failureOrUnavailable)||!list(action.failureEvidence))
            add(key,'record underlying behavior, real user entry result and failure or unavailable handling evidence');
        } else if(action.status==='blocked'){
          if(!isText(action.reason)||!isText(action.next)) add(key,'name the blocked action and next verification');
          if(release) add(key,'this action is blocked; do not ship it');
        } else add(key,'action status must be passed or blocked');
      }
    } else add('actionScope','list every changed action or explain why none changed');
  }
  if (keys.every(key=>rows[key]?.status==='not-applicable')) add('pillars','a user-facing surface cannot waive all checks');
  return failures;
}
if(require.main===module){
  const args=process.argv.slice(2),mode=args.shift(),path=args.shift();
  if (!['--review','--release'].includes(mode)||!path||args.length){console.error('Usage: node scripts/check-product-experience.cjs --review|--release receipt.json');process.exitCode=2;}
  else try{
    const errors=validate(JSON.parse(fs.readFileSync(path,'utf8')),mode==='--release');
    if(errors.length){console.error(errors.join('\n'));process.exitCode=1;}
    else console.log('Five-pillar receipt validated ('+mode.slice(2)+'). Evidence still requires reviewer verification.');
  }catch(e){console.error(e.message);process.exitCode=1;}
}
module.exports={keys,validate};
