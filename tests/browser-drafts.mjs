import fs from 'node:fs';
import vm from 'node:vm';
import assert from 'node:assert/strict';
const source=fs.readFileSync('src/web/app.js','utf8');
const prefix=source.slice(0,source.indexOf('function entry('));
const elements=new Map();
const node=id=>{if(!elements.has(id))elements.set(id,{hidden:true,elements:{kind:{value:'track'},title:{value:'unsent'},artist:{value:''},isrc:{value:''},name:{value:''},genres:{value:''},artists:{value:''},notes:{value:''},description:{value:''},provider:{value:''},quality:{value:''}},children:[],value:''});return elements.get(id);};
const pin={deployment_id:'deployment',generation:'generation'};
let calls=0, mode='reset', releaseBody, bodyStarted;
const ctx=vm.createContext({document:{getElementById:node},location:{origin:'https://example.invalid'},structuredClone,fetch:async(path,options)=>{calls++;if(path==='/api/v1/dataset')return{ok:true,json:async()=>pin};if(mode==='deferred'){return {status:200,ok:true,headers:{get:n=>n.endsWith('Deployment')?pin.deployment_id:pin.generation},json:()=>new Promise(resolve=>{releaseBody=resolve;bodyStarted();})};}assert.equal(options.headers['X-GrooveDL-Account'],'alice');const result={status:mode==='auth'?401:409,ok:false,headers:{get:n=>n.endsWith('Deployment')?pin.deployment_id:pin.generation},json:async()=>({error:{code:'reset_required'}})};result.clone=()=>result;return result;}});
vm.runInContext(prefix+'\nlet editingProfile=null,playlistDraft=null,settingsDirty=false,settingsRecord=null,youtubeDraft=[],songDraft=[];me={id:"alice"};token="session";',ctx);
mode='deferred';const started=new Promise(resolve=>{bodyStarted=resolve;});const pending=vm.runInContext('api("/api/v1/favourites")',ctx);const rejection=assert.rejects(pending,/reset required/);await started;mode='reset';
await assert.rejects(vm.runInContext('api("/api/v1/favourites")',ctx),/reset required/);
releaseBody({cursor:42});await rejection;
assert.equal(vm.runInContext('datasetFrozen',ctx),true);
assert.equal(vm.runInContext('savedDrafts.get(draftKey())[0].drafts.favourite.title',ctx),'unsent');
const count=calls;await assert.rejects(vm.runInContext('api("/api/v1/favourites/sync","POST",{})',ctx),/reset required/);assert.equal(calls,count);
vm.runInContext('me={id:"bob"};updateDraftNotice()',ctx);assert.equal(node('draft-recovery').hidden,true);
vm.runInContext('me={id:"alice"};updateDraftNotice()',ctx);assert.equal(node('draft-recovery').hidden,false);
const reportSource=source.slice(source.indexOf('function report('),source.indexOf('async function refresh('));
vm.runInContext('function clearSession(){me=null;token="";}'+reportSource+'\nreport({status:401,message:"Expired"});',ctx);
assert.match(node('auth-error').textContent,/retained/);assert.equal(vm.runInContext('savedDrafts.size',ctx),1);
console.log('Browser draft isolation, reset freeze and 401 preservation passed');

 // Exercise actual recovery actions, with a native promise continuation switch.
 let release, startedResolve, downloaded=[],confirmed=0;
 const nativeFetch=ctx.fetch;
 ctx.fetch=async(path,options)=>{
  if(path==='/api/v1/dataset/recovery')return {ok:true,json:()=>new Promise(resolve=>{release=resolve;startedResolve();})};
  if(path==='/api/v1/me')return {ok:true,json:()=>new Promise(resolve=>{release=resolve;startedResolve();})};
  return nativeFetch(path,options);
 };
 ctx.URL={createObjectURL:blob=>{downloaded.push(blob);return 'blob:test';},revokeObjectURL:()=>{}};
 ctx.Blob=Blob;ctx.setTimeout=()=>{};ctx.confirm=()=>{confirmed++;return true;};ctx.document.createElement=()=>({click(){}});
 ctx.document.querySelectorAll=()=>[];
 // Use real clearSession with reset helpers mocked only at the DOM boundary.
 const clear=source.slice(source.indexOf('function clearSession('),source.indexOf('function report('));
 vm.runInContext('let profileCursor=0,profileSelection=null;function resetSongs(){} function resetYoutube(){} function resetLibrary(){} function resetProfile(){} function updateFavouriteFields(){}'+clear,ctx);
 for(const name of ['profile-list','favourite-list','device-list','user-list'])node(name).replaceChildren=()=>{};
 node('favourite-form').reset=()=>{node('favourite-form').elements.title.value='';};
 const restore=source.slice(source.indexOf('function beginAuth('),source.indexOf('async function loadDevices('));
 vm.runInContext(restore+'\nfunction view(){} async function refresh(){}',ctx);
 const bindAlice=()=>vm.runInContext('me={id:"alice",username:"Alice"};token="alice-device";',ctx);
 const switchBob=()=>vm.runInContext('clearSession();me={id:"bob",username:"Bob"};token="bob-device";',ctx);
 bindAlice();node('favourite-form').elements.title.value='latest';
 let started2=new Promise(r=>{startedResolve=r;});let action=vm.runInContext('exportDrafts()',ctx);await started2;release({account_id:'alice'});await action;
 assert.equal(downloaded.length,1);assert.match(await downloaded[0].text(),/latest/);
 for(const fn of ['exportDrafts','discardDrafts']){
  bindAlice();started2=new Promise(r=>{startedResolve=r;});action=vm.runInContext(fn+'()',ctx);
  const failed=assert.rejects(action,/Account changed/);await started2;
  release({account_id:'alice'});queueMicrotask(switchBob);await failed;
  assert.equal(downloaded.length,1);assert.equal(confirmed,0);
  assert.equal(vm.runInContext('savedDrafts.size',ctx),1);
 }
 bindAlice();started2=new Promise(r=>{startedResolve=r;});action=vm.runInContext('restoreSession()',ctx);await started2;
 switchBob();node('favourite-form').elements.title.value='Bob draft';
 release({id:'alice',device_id:'old-alice',username:'Alice'});await action;
 assert.equal(vm.runInContext('me.id',ctx),'bob');assert.equal(node('favourite-form').elements.title.value,'Bob draft');
 console.log('Recovery continuation races and stale authentication binding verified');

 // All retained drafts are scanned; blocked archives stay in memory.
 bindAlice();vm.runInContext('savedDrafts.get(draftKey()).push({drafts:{profile:{original:{metadata:{accountToken:"SYNTHETIC"}}}}})',ctx);
 started2=new Promise(r=>{startedResolve=r;});action=vm.runInContext('exportDrafts()',ctx);
 const blocked=assert.rejects(action,/Draft export blocked/);await started2;release({account_id:'alice'});await blocked;
 assert.equal(downloaded.length,1);assert.equal(vm.runInContext('savedDrafts.has(draftKey())',ctx),true);
 const exportSource=source.slice(source.indexOf('async function exportPersonal('),source.indexOf("$('personal-export').onclick="));
 vm.runInContext(exportSource+'\ndatasetFrozen=false;',ctx);
 let releaseBlob,startedBlob;ctx.fetch=async(path,options)=>{
  assert.equal(path,'/api/v1/export');assert.equal(options.headers['X-GrooveDL-Account'],'alice');assert.equal(options.headers['X-GrooveDL-Deployment'],pin.deployment_id);assert.equal(options.headers['X-GrooveDL-Generation'],pin.generation);
  return {status:200,ok:true,headers:{get:n=>n.endsWith('Deployment')?pin.deployment_id:pin.generation},blob:()=>new Promise(r=>{releaseBlob=r;startedBlob();})};
 };
 bindAlice();let waitBlob=new Promise(r=>{startedBlob=r;});action=vm.runInContext('exportPersonal()',ctx);await waitBlob;releaseBlob(new Blob(['{}']));await action;assert.equal(downloaded.length,2);
 bindAlice();waitBlob=new Promise(r=>{startedBlob=r;});action=vm.runInContext('exportPersonal()',ctx);const staleExport=assert.rejects(action,/Account changed/);await waitBlob;switchBob();releaseBlob(new Blob(['{}']));await staleExport;assert.equal(downloaded.length,2);
 console.log('Sensitive draft archive block and personal export body-race fencing verified');

 // Exact transport and structural merge: no Number conversion of opaque decimal or int64 tokens.
 const exactSource=source.slice(source.indexOf('const decimalTokens='),source.indexOf('const $='));
 const exactCtx=vm.createContext({});vm.runInContext(exactSource+'\nfunction quarantined(r){return r.quarantined===true||r.metadata===null;}',exactCtx);
 assert.equal(vm.runInContext('stringifyExact(parseExact(\'{"n":9223372036854775807,"x":1.00000000000000000001}\'))',exactCtx),'{"n":9223372036854775807,"x":1.00000000000000000001}');
 assert.equal(vm.runInContext('equalExact(parseExact("1.00"),parseExact("1e0"))',exactCtx),true);
 assert.equal(vm.runInContext('equalExact(parseExact("9007199254740992"),parseExact("9007199254740993"))',exactCtx),false);
 assert.equal(vm.runInContext('stringifyExact(mergePortable(parseExact(\'{"schema_version":1,"quality_intent":"standard","x":1.00000000000000000001}\'),parseExact(\'{"schema_version":1,"quality_intent":"lossless_preferred","x":1.00000000000000000001}\'),{metadata:parseExact(\'{"schema_version":1,"quality_intent":"standard","x":9223372036854775807}\')}))',exactCtx),'{"metadata":{"schema_version":1,"quality_intent":"lossless_preferred","x":9223372036854775807}}');
 assert.equal(vm.runInContext('mergePortable({schema_version:1,x:1},{schema_version:1,x:2},{metadata:{schema_version:1,x:3}}).conflicts[0]',exactCtx),'x');
 assert.throws(()=>vm.runInContext('parseExact(\'{"x":1,"x":2}\')',exactCtx));
 console.log('Exact browser JSON and portable merge checks passed');

 const exactFixture=fs.readFileSync('tests/fixtures/exact-metadata.json','utf8').trim();
 assert.equal(vm.runInContext('stringifyExact(parseExact('+JSON.stringify(exactFixture)+'))',exactCtx),exactFixture);
 assert.equal(vm.runInContext('equalExact(parseExact('+JSON.stringify(exactFixture)+').extension,parseExact("9007199254740993"))',exactCtx),false);
 console.log('Shared exact metadata collision fixture passed');

 // Exercise the real portableWrite loop, not only its merge helper.
 const writer=source.slice(source.indexOf('async function portableWrite('),source.indexOf('async function profileWrite('));
 const writeCtx=vm.createContext({});vm.runInContext(exactSource+'\nfunction quarantined(r){return r.quarantined===true||r.metadata===null;} function recoveryContext(){return {epoch:0};} function assertRecoveryContext(){}'+writer,writeCtx);
 const baseRecord={revision:1,metadata:{schema_version:1,provider_preference:'automatic',quality_intent:'standard'}};
 const local={key:'settings',kind:'preferences',base_revision:1,deleted:false,metadata:{...baseRecord.metadata,quality_intent:'lossless_preferred'}};
 writeCtx.original=baseRecord;writeCtx.local=local;
 let writes=[];
 const remote={revision:2,metadata:{...baseRecord.metadata,provider_preference:'tido'}};
 writeCtx.api=async(path,method,body)=>{writes.push(JSON.parse(JSON.stringify(body)));return {results:[writes.length===1?{status:'conflict',current:remote}:{status:'applied',revision:3}]};};
 await vm.runInContext('portableWrite("library",local,original)',writeCtx);
 assert.equal(writes.length,2);assert.equal(writes[1].changes[0].base_revision,2);assert.equal(writes[1].changes[0].metadata.provider_preference,'tido');assert.equal(writes[1].changes[0].metadata.quality_intent,'lossless_preferred');
 for(const current of [{revision:2,metadata:{...baseRecord.metadata,quality_intent:'data_saver'}},{revision:2,deleted:true,metadata:{}},{revision:2,quarantined:true,metadata:null}]){
  writes=[];writeCtx.api=async(path,method,body)=>{writes.push(body);return {results:[{status:'conflict',current}]};};
  await assert.rejects(vm.runInContext('portableWrite("library",local,original)',writeCtx),/Conflicting fields|Draft retained/);assert.equal(writes.length,1);assert.equal(local.base_revision,1);
 }
 console.log('Actual portableWrite retry, overlap, tombstone and quarantine stops verified');
