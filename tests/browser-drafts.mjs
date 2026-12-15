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
