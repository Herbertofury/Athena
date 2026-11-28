// Pure command selection for the synthetic Lab acceptance harness.
const path=require('node:path');
function labRuntimeTarget(env,platform,cwd){
 const windows=platform==='win32',paths=windows?path.win32:path.posix;
 const absolute=value=>paths.resolve(cwd,value);
 const portable=env.ATHENA_TEST_PORTABLE_PACKAGE?absolute(env.ATHENA_TEST_PORTABLE_PACKAGE):null;
 const expected=env.ATHENA_LAB_BINARY?absolute(env.ATHENA_LAB_BINARY):null;
 const exe='atlas-lab'+(windows?'.exe':'');
 const binary=portable?paths.join(portable,exe):expected||absolute(paths.join('engineering','apps','atlas-lab','target','debug',exe));
 const pkg=portable?paths.join(portable,'runtime'):absolute(env.ATHENA_RUNTIME_PACKAGE||'public');
 const python=env.ATHENA_FOUNDRY_PYTHON||(windows?'python':'python3');
 const launcher=portable?paths.join(portable,'launch.py'):null;
 const comparable=value=>windows?absolute(value).toLowerCase():absolute(value);
 return {portable,expected,binary,pkg,python,launcher,stopSignal:windows?'SIGTERM':'SIGINT',
  start:(journal,database)=>{
   if(!portable)return [binary,['serve-athena',journal,pkg]];
   if(!journal||!database||comparable(journal)===comparable(database))
    throw Error('Portable acceptance requires separate synthetic journal and Foundry stores');
   return [python,['-B',launcher,'--database',database,'--journal',journal]];
  }};
}
module.exports={labRuntimeTarget};
