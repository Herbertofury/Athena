const {test}=require('node:test'),assert=require('node:assert/strict');
const {labRuntimeTarget}=require('../scripts/lab-runtime-target.cjs');

test('Windows runs the extracted renderer via its Python launcher, not the checkout binary',()=>{
 const t=labRuntimeTarget({ATHENA_TEST_PORTABLE_PACKAGE:'candidate extracted',
  ATHENA_LAB_BINARY:'D:/build/atlas-lab.exe',ATHENA_RUNTIME_PACKAGE:'not-used',
  ATHENA_FOUNDRY_PYTHON:'C:/Python 3/python.exe'},'win32','D:\\a\\Athena');
 assert.equal(t.binary,'D:\\a\\Athena\\candidate extracted\\atlas-lab.exe');
 assert.equal(t.expected,'D:\\build\\atlas-lab.exe');
 assert.equal(t.pkg,'D:\\a\\Athena\\candidate extracted\\runtime');
 assert.equal(t.stopSignal,'SIGTERM');
 assert.deepEqual(t.start('C:\\Temp\\job data\\journal.sqlite','C:\\Temp\\job data\\foundry.sqlite'),[
  'C:/Python 3/python.exe',['-B','D:\\a\\Athena\\candidate extracted\\launch.py',
   '--database','C:\\Temp\\job data\\foundry.sqlite','--journal','C:\\Temp\\job data\\journal.sqlite']]);
});
test('Linux direct-engine acceptance retains its previous target and arguments',()=>{
 const t=labRuntimeTarget({ATHENA_LAB_BINARY:'/tmp/test engine/atlas-lab',ATHENA_RUNTIME_PACKAGE:'public-preview'},
  'linux','/checkout');
 assert.equal(t.portable,null);assert.equal(t.python,'python3');assert.equal(t.stopSignal,'SIGINT');
 assert.deepEqual(t.start('/tmp/journal',undefined),['/tmp/test engine/atlas-lab',['serve-athena','/tmp/journal','/checkout/public-preview']]);
});
test('Linux can rehearse the portable path with the same separate fixture stores',()=>{
 const t=labRuntimeTarget({ATHENA_TEST_PORTABLE_PACKAGE:'candidate-extracted'},'linux','/checkout');
 assert.equal(t.binary,'/checkout/candidate-extracted/atlas-lab');
 assert.deepEqual(t.start('/tmp/owned/journal','/tmp/owned/foundry'),['python3',['-B','/checkout/candidate-extracted/launch.py',
  '--database','/tmp/owned/foundry','--journal','/tmp/owned/journal']]);
 assert.equal(labRuntimeTarget({},'win32','C:\\code').python,'python');
});

test('Portable runner fails before spawning when the two stores alias',()=>{
 const windows=labRuntimeTarget({ATHENA_TEST_PORTABLE_PACKAGE:'candidate'},'win32','C:/ci');
 assert.throws(()=>windows.start('C:/CI/fixtures/work.sqlite','c:/ci/fixtures/other/../WORK.sqlite'),/separate synthetic/);
 assert.throws(()=>windows.start('C:/ci/journal.sqlite',undefined),/separate synthetic/);
 const posix=labRuntimeTarget({ATHENA_TEST_PORTABLE_PACKAGE:'candidate'},'linux','/ci');
 assert.throws(()=>posix.start('/ci/fixtures/work.sqlite','/ci/fixtures/other/../work.sqlite'),/separate synthetic/);
});
