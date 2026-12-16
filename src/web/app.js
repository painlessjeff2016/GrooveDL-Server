'use strict';
// Exact JSON transport. All integer tokens become safe Number or BigInt;
// noninteger tokens use a private WeakMap-backed wrapper, never a user-controlled tag.
const decimalTokens=new WeakMap();
function exactDecimal(raw){
 const o=Object.freeze(Object.create(null));decimalTokens.set(o,raw);return o;
}
function parseExact(raw){
 let i=0;const ws=()=>{while(i<raw.length&&/[ \t\r\n]/.test(raw[i]))i++;};
 const fail=()=>{throw new Error('Invalid or unsupported JSON response.');};
 function str(){const start=i++;while(i<raw.length){const c=raw[i++];if(c==='\\'){i++;continue;}if(c==='"')return JSON.parse(raw.slice(start,i));}return fail();}
 function val(depth=0){
  if(depth>128)return fail();ws();const c=raw[i];
  if(c==='"')return str();
  if(c==='{'){i++;ws();const o=Object.create(null);if(raw[i]==='}'){i++;return o;}while(true){ws();if(raw[i]!=='"')return fail();const k=str();if(Object.hasOwn(o,k))return fail();ws();if(raw[i++]!==':')return fail();o[k]=val(depth+1);ws();const sep=raw[i++];if(sep==='}')return o;if(sep!==',')return fail();}}
  if(c==='['){i++;ws();const a=[];if(raw[i]===']'){i++;return a;}while(true){a.push(val(depth+1));ws();const sep=raw[i++];if(sep===']')return a;if(sep!==',')return fail();}}
  for(const [word,v] of [['true',true],['false',false],['null',null]])if(raw.startsWith(word,i)){i+=word.length;return v;}
  const m=/-?(?:0|[1-9][0-9]*)(?:\.[0-9]+)?(?:[eE][+-]?[0-9]+)?/y;m.lastIndex=i;const match=m.exec(raw);
  if(!match)return fail();const n=match[0];i+=n.length;
  if(!/[.eE]/.test(n)){const b=BigInt(n);return b>=BigInt(Number.MIN_SAFE_INTEGER)&&b<=BigInt(Number.MAX_SAFE_INTEGER)?Number(b):b;}
  return exactDecimal(n);
 }
 const v=val();ws();if(i!==raw.length)return fail();return v;
}
function stringifyExact(v,pretty=false){
 const space=pretty?'  ':'';
 function encode(x,depth){
  if(x===null)return 'null';
  if(typeof x==='bigint')return x.toString();
  if(typeof x==='number'){if(!Number.isSafeInteger(x))throw new Error('Unsafe numeric value.');return String(x);}
  if(typeof x==='string'||typeof x==='boolean')return JSON.stringify(x);
  if(x===undefined)return undefined;
  if(decimalTokens.has(x))return decimalTokens.get(x);
  const pad=n=>space.repeat(n),sep=pretty?',\n':',',prefix=pretty?'\n':'';
  if(Array.isArray(x)){const parts=x.map(v=>pad(depth+1)+(encode(v,depth+1)??'null'));return parts.length?'['+prefix+parts.join(sep)+prefix+pad(depth)+']':'[]';}
  if(typeof x!=='object')throw new Error('Unsupported JSON value.');
  const parts=Object.entries(x).filter(([,v])=>v!==undefined).map(([k,v])=>pad(depth+1)+JSON.stringify(k)+(pretty?': ':':')+encode(v,depth+1));
  return parts.length?'{'+prefix+parts.join(sep)+prefix+pad(depth)+'}':'{}';
 }
 return encode(v,0);
}
const cloneExact=v=>parseExact(stringifyExact(v));
function numberToken(v){return typeof v==='bigint'||typeof v==='number'?String(v):v&&typeof v==='object'?decimalTokens.get(v):undefined;}
function numericCanonical(s){
 const m=/^(-?)([0-9]+)(?:\.([0-9]+))?(?:[eE]([+-]?[0-9]+))?$/.exec(s);
 const frac=m[3]||'',digits=(m[2]+frac).replace(/^0+/,'');if(!digits)return '0';
 const trimmed=digits.replace(/0+$/,'');return m[1]+trimmed+'e'+(BigInt(m[4]||'0')+BigInt(digits.length-trimmed.length-frac.length));
}
function equalExact(a,b){
 if(a===b)return true;
 const x=numberToken(a),y=numberToken(b);if(x!==undefined||y!==undefined)return x!==undefined&&y!==undefined&&numericCanonical(x)===numericCanonical(y);
 if(a===null||b===null||typeof a!=='object'||typeof b!=='object'||Array.isArray(a)!==Array.isArray(b))return false;
 const keys=Object.keys(a);return keys.length===Object.keys(b).length&&keys.every(k=>Object.hasOwn(b,k)&&equalExact(a[k],b[k]));
}
function validRevision(v){return (typeof v==='bigint'||Number.isSafeInteger(v))&&v>=1&&v<=9223372036854775807n;}
function mergePortable(base,local,remote){
 if(!remote||remote.deleted||quarantined(remote)||base.schema_version!==1||local.schema_version!==1||remote.metadata?.schema_version!==1)return {blocked:true};
 const md=cloneExact(remote.metadata),conflicts=[];
 const missing=Symbol('missing'),get=(o,k)=>Object.hasOwn(o,k)?o[k]:missing;
 for(const k of new Set([...Object.keys(base),...Object.keys(local)])){
  const b=get(base,k),l=get(local,k),r=get(remote.metadata,k);
  if(equalExact(b,l))continue;
  if(!equalExact(b,r)&&!equalExact(l,r)){conflicts.push(k);continue;}
  if(l===missing)delete md[k];else md[k]=cloneExact(l);
 }
 return conflicts.length?{conflicts}:{metadata:md};
}

const $=id=>document.getElementById(id);
let token='', me=null, registering=false, favouriteCursor=0;
let datasetPromise=null, datasetPin=null, datasetFrozen=false, operationEpoch=0, authAttempt=0;
const savedDrafts=new Map();
function guardedPath(path){return /^\/api\/v1\/(favourites|profiles|library|songs|media\/mappings|history|taste\/sanitize|export)(?:[/?]|$)/.test(path);}
function pinnedDataset(){
 if(!datasetPromise)datasetPromise=fetch('/api/v1/dataset',{cache:'no-store',credentials:'same-origin'}).then(r=>{if(!r.ok)throw new Error('Cannot discover dataset');return r.json();}).then(id=>{datasetPin=id;return id;}).catch(e=>{datasetPromise=null;throw e;});
 return datasetPromise;
}
const reservedPortableKeys=new Set(["password","passwordhash","token","accesstoken","refreshtoken","authorization","cookie","credentials","apikey","secret","clientsecret","addonurl","addonurls","mediaurl","streamurl","downloadurl","serverurl","syncurl","synctoken","eclipseprofile","playbackcheckpoint","queue","audiorouting","outputdevice","downloadpath","cache","updater","installsettings","continueplaying","accounttoken"]);
function unsafePortable(v){
 return v!==null&&typeof v==='object'&&Object.entries(v).some(([k,x])=>reservedPortableKeys.has(k.replace(/[^A-Za-z0-9]/g,'').toLowerCase())||unsafePortable(x));
}
function unsafeNumber(v){return typeof v==='number'&&!Number.isSafeInteger(v)||v!==null&&typeof v==='object'&&Object.values(v).some(unsafeNumber);}
function quarantined(r){return r?.quarantined===true||r?.metadata===null||unsafePortable(r?.metadata);}
function draftKey(){return me&&datasetPin?JSON.stringify([location.origin,datasetPin.deployment_id,me.id]):null;}
function formValues(id,names){const f=$(id).elements;return Object.fromEntries(names.map(n=>[n,f[n].value]));}
function stashDrafts(){
 const key=draftKey();if(!key)return false;
 const favourite=formValues('favourite-form',['kind','title','artist','isrc']);
 const profile=formValues('profile-form',['name','genres','artists','notes']);
 const pf=$('profile-form').elements;for(const k of ['artist_rules','genre_rules'])if(pf[k])profile[k]=pf[k].value;
 const playlist=formValues('playlist-form',['name','description']);
 const tracks=Array.from($('playlist-tracks').children).map(row=>({...row.track,title:row.querySelector('[data-title]').value,artist:row.querySelector('[data-artist]').value}));
 const drafts={};
 if(favourite.title||favourite.artist||favourite.isrc)drafts.favourite=favourite;
 if(editingProfile||Object.values(profile).some(Boolean))drafts.profile={fields:profile,original:editingProfile};
 if(playlistDraft?.revision||playlist.name||playlist.description||tracks.length)drafts.playlist={fields:playlist,original:playlistDraft,tracks};
 if(settingsDirty)drafts.preferences={fields:formValues('settings-form',['provider','quality']),original:settingsRecord};
 if(youtubeDraft.length)drafts.youtube={destination:$('youtube-destination').value,playlists:youtubeDraft};
 if(songDraft.length)drafts.songs=songDraft;
 if(!Object.keys(drafts).length)return savedDrafts.has(key);
 const previous=savedDrafts.get(key)||[];
 previous.push(cloneExact({format:'groovedl-unsent-drafts',account_id:me.id,dataset:datasetPin,drafts}));
 savedDrafts.set(key,previous);updateDraftNotice();return true;
}
function updateDraftNotice(){const key=draftKey();$('draft-recovery').hidden=!key||!savedDrafts.has(key);}
function recoveryContext(){return Object.freeze({key:draftKey(),owner:me?.id,session:token,epoch:operationEpoch,attempt:authAttempt,pin:datasetPin});}
function assertRecoveryContext(c){
 if(c.key!==draftKey()||c.owner!==me?.id||c.session!==token||c.epoch!==operationEpoch||c.attempt!==authAttempt||c.pin!==datasetPin)throw new Error('Account changed during draft recovery.');
}
async function verifyDraftOwner(c){
 const {key,owner}=c;
 if(!key)return null;
 assertRecoveryContext(c);
 const r=await fetch('/api/v1/dataset/recovery',{headers:{'X-GrooveDL-Web':'1','X-GrooveDL-Account':owner},credentials:'same-origin',cache:'no-store'});
 if(!r.ok)throw new Error('Sign in to the original account to recover drafts.');
 const identity=await r.json();
 assertRecoveryContext(c);
 if(identity.account_id!==owner)throw new Error('Account changed during draft recovery.');
 return key;
}
async function exportDrafts(){
 const context=recoveryContext();const key=await verifyDraftOwner(context);assertRecoveryContext(context);if(!key)return;
 stashDrafts();if(!savedDrafts.has(key))return;
 const archive=savedDrafts.get(key);
 if(unsafePortable(archive))throw new Error('Draft export blocked: retained metadata contains reserved sensitive fields. Drafts remain in this tab.');
 assertRecoveryContext(context);
 const url=URL.createObjectURL(new Blob([stringifyExact(archive,true)],{type:'application/json'}));
 const a=document.createElement('a');a.href=url;a.download='groovedl-unsent-drafts.json';assertRecoveryContext(context);a.click();setTimeout(()=>URL.revokeObjectURL(url),1000);
}
async function discardDrafts(){
 const context=recoveryContext();const key=await verifyDraftOwner(context);assertRecoveryContext(context);
 if(key&&confirm('Discard retained unsent drafts?')){assertRecoveryContext(context);savedDrafts.delete(key);updateDraftNotice();}
}
function resetError(){const e=new Error('Server dataset reset required. Synchronization is frozen. Export unsent drafts, then reload and review the restored library.');e.status=409;e.code='reset_required';return e;}
function freezeDataset(){if(!datasetFrozen){stashDrafts();datasetFrozen=true;operationEpoch++;}return resetError();}
async function api(path,method='GET',data){
 const headers={'X-GrooveDL-Web':'1'};
 const guarded=guardedPath(path), epoch=operationEpoch, session=token, owner=me?.id;
 function checkCurrent(){if(guarded&&(epoch!==operationEpoch||session!==token||owner!==me?.id||datasetFrozen))throw datasetFrozen?resetError():new Error('Session changed; request ignored.');}
 checkCurrent();
 const pinned=guarded?await pinnedDataset():null;
 checkCurrent();
 if(pinned){if(!owner)throw new Error('No pinned account');headers['X-GrooveDL-Account']=owner;headers['X-GrooveDL-Deployment']=pinned.deployment_id;headers['X-GrooveDL-Generation']=pinned.generation;}
 if(data!==undefined)headers['Content-Type']='application/json';
 const r=await fetch(path,{method,headers,body:data===undefined?undefined:stringifyExact(data),cache:'no-store',credentials:'same-origin'});
 checkCurrent();
 const payload=await (typeof r.text==='function'?r.text().then(parseExact):r.json()).catch(e=>{if(r.ok)throw e;return null;});
 checkCurrent();
 if(pinned&&r.status!==401){
  const mismatch=r.headers.get('X-GrooveDL-Deployment')!==pinned.deployment_id||r.headers.get('X-GrooveDL-Generation')!==pinned.generation;
  const reset=r.status===409&&payload?.error?.code==='reset_required';
  if(r.status===409&&payload?.error?.code==='account_changed'){operationEpoch++;const e=new Error('Browser account changed in another tab. Sign in again to the original account.');e.status=401;throw e;}
  if(mismatch||reset)throw freezeDataset();
  if(datasetFrozen)throw resetError();
 }
 if(!r.ok){const authConflict=r.status===409&&/^\/api\/v1\/(?:web\/)?(?:register|setup)$/.test(path);const e=new Error(authConflict?'Account already exists':({400:'Invalid input',401:'Invalid credentials or expired session',403:'Access denied or invalid invitation',404:'Not found',409:'Request conflict',429:'Too many requests'})[r.status]||'Request failed ('+r.status+')');e.status=r.status;throw e;}
 checkCurrent();return payload;
}
async function sanitizeRecord(resource,r,refresh){
 if(!quarantined(r)||!validRevision(r.revision))throw new Error('Record cannot be sanitized by this browser.');
 const context=recoveryContext();
 if(!confirm('Remove reserved sensitive fields from this current record? Historical database entries and backups are not erased.'))return;
 assertRecoveryContext(context);
 await api('/api/v1/taste/sanitize','POST',{resource,key:r.key,base_revision:r.revision,confirmed:true});
 assertRecoveryContext(context);
 await refresh();$('notice').textContent='Current record sanitized. Historical copies remain in protected storage.';
}
function quarantineEntry(parent,r,resource,refresh){
 let action;
 if((resource==='profiles'&&r.kind==='profile')||(resource==='library'&&r.kind==='preferences')){
 action=document.createElement('button');action.textContent='Sanitize current record';action.onclick=async()=>{action.disabled=true;try{await sanitizeRecord(resource,r,refresh);}catch(e){report(e);}finally{action.disabled=false;}};
 }
 entry(parent,r.key,'Quarantined · metadata withheld · revision '+r.revision,action);
}
function entry(parent,title,detail,action){
 const row=document.createElement('div');row.className='entry';const text=document.createElement('div');const strong=document.createElement('strong');strong.textContent=title;const small=document.createElement('small');small.textContent=detail;text.append(strong,small);row.append(text);if(action)row.append(action);parent.append(row);
}
function clearSession(){authAttempt++;operationEpoch++;$('draft-recovery').hidden=true;resetSongs();resetYoutube();resetLibrary();$('show-inactive').checked=false;resetProfile();profileCursor=0;profileSelection=null;$('profile-list').replaceChildren();$('profile-count').textContent='—';$('active-profile').textContent='';$('profile-more').hidden=true;$('profile-clear-active').hidden=true;$('favourite-list').replaceChildren();$('favourite-count').textContent='—';$('favourite-form').reset();updateFavouriteFields();$('favourite-more').hidden=true;favouriteCursor=0;token='';me=null;$('dashboard').hidden=true;$('auth').hidden=false;$('logout').hidden=true;$('account').textContent='';$('invite-code').value='';$('invite-output').hidden=true;$('device-list').replaceChildren();$('user-list').replaceChildren();$('user-count').textContent='—';$('device-count').textContent='—';document.querySelectorAll('.admin').forEach(e=>e.hidden=true);}
function report(e){if(e.status===401){const preserved=stashDrafts();clearSession();$('auth-error').textContent=e.message+(preserved?' Unsent drafts retained in this tab; sign into the same account to export them. Do not reload yet.':'');}else $('notice').textContent=e.message;}
async function refresh(){
 await loadFavourites();
 await loadProfiles();
 await loadDevices();
 await loadLibrary();
 if(me.role==='admin'){const users=await api('/api/v1/users');$('user-count').textContent=users.length;$('user-list').replaceChildren();for(const u of users)entry($('user-list'),u.username,u.role+' · '+u.created_at);}
 try{const h=await api('/health');$('health').textContent='● Operational · v'+h.version+' · SQLite';$('health').className='good';}catch(e){$('health').textContent='Health check failed';$('health').className='';}
}
function view(name){if(!me||(['users','invites'].includes(name)&&me.role!=='admin'))return;for(const v of ['overview','devices','users','invites','favourites','profiles','playlists','settings','backups','imports','songs'])$(v).hidden=v!==name;document.querySelectorAll('[data-view]').forEach(b=>b.classList.toggle('active',b.dataset.view===name));$('heading').textContent=({overview:'Overview',devices:'My devices',users:'Users',invites:'Invitations',favourites:'Favourites',profiles:'Taste profiles',playlists:'Playlists',settings:'Preferences',backups:'Backups',imports:'Import library',songs:'Music Library'})[name];$('notice').textContent='';if(name==='favourites')loadFavourites().catch(report);if(name==='profiles')loadProfiles().catch(report);if(name==='songs')loadSongs().catch(report);if(name==='devices')loadDevices().catch(report);if(name==='playlists'||name==='settings')loadLibrary().catch(report);}
$('switch').onclick=()=>{registering=!registering;$('auth-title').textContent=registering?'Create account':'Welcome back';$('submit').textContent=registering?'Register':'Sign in';$('switch').textContent=registering?'Already registered? Sign in':'Have an invitation? Register';$('invite-field').hidden=!registering;$('login').elements.invitation.required=registering;$('login').elements.password.autocomplete=registering?'new-password':'current-password';$('auth-error').textContent='';};
$('login').onsubmit=async e=>{e.preventDefault();const attempt=beginAuth();$('submit').disabled=true;$('auth-error').textContent='';try{const f=new FormData(e.target);const data={username:f.get('username'),password:f.get('password'),device:'Web dashboard'};if(registering)data.invitation=f.get('invitation');const expected=await api('/api/v1/web/'+(registering?'register':'login'),'POST',data);if(!currentAuth(attempt))return;e.target.reset();await restoreSession(attempt,expected);}catch(err){if(currentAuth(attempt)){if(me){report(err);}else{clearSession();$('auth-error').textContent=err.message;}}}finally{$('submit').disabled=false;}};
document.querySelectorAll('[data-view]').forEach(b=>b.onclick=()=>view(b.dataset.view));
$('draft-export').onclick=()=>exportDrafts().catch(report);
$('draft-discard').onclick=()=>discardDrafts().catch(report);
window.addEventListener('beforeunload',e=>{if(savedDrafts.size){e.preventDefault();e.returnValue='';}});
$('logout').onclick=async()=>{const attempt=beginAuth();try{await api('/api/v1/web/logout','POST');if(currentAuth(attempt))clearSession();}catch(e){if(currentAuth(attempt))report(e);}};
$('create-invite').onclick=async()=>{const b=$('create-invite');b.disabled=true;try{const r=await api('/api/v1/invitations','POST');$('invite-code').value=r.invitation;$('invite-output').hidden=false;}catch(e){report(e);}finally{b.disabled=false;}};
$('copy-invite').onclick=async()=>{try{await navigator.clipboard.writeText($('invite-code').value);$('notice').textContent='Invitation copied.';}catch{ $('invite-code').select();$('notice').textContent='Copy the selected code manually.';}};

async function loadFavourites(more=false){
 const session=token;
 const page=await api('/api/v1/favourites?after='+(more?favouriteCursor:0));
 if(!session||session!==token)return;
 const list=$('favourite-list');if(!more)list.replaceChildren();
 $('favourite-count').textContent=page.count;favouriteCursor=page.cursor;$('favourite-more').hidden=!page.has_more;
 for(const f of page.items){
  if(quarantined(f)){quarantineEntry(list,f);continue;}
  const b=document.createElement('button');b.textContent='Remove';
  b.onclick=async()=>{if(!confirm('Remove this favourite?'))return;try{const r=await api('/api/v1/favourites/sync','POST',{changes:[{key:f.key,kind:f.kind,base_revision:f.revision,deleted:true,metadata:{}}]});await loadFavourites();if(r.results[0].status==='conflict')$('notice').textContent='Changed on another device. Review the refreshed library.';}catch(e){report(e);}};
  entry(list,f.metadata.title||f.key,[f.kind,f.metadata.artist].filter(Boolean).join(' · '),b);
 }
 if(!page.count)list.textContent='No favourites yet.';
}
$('favourite-more').onclick=()=>loadFavourites(true).catch(report);
$('favourite-refresh').onclick=()=>loadFavourites().catch(report);
$('favourite-form').onsubmit=async e=>{
 e.preventDefault();const button=e.target.querySelector('button');button.disabled=true;
 try{
 const f=new FormData(e.target),kind=f.get('kind'),title=f.get('title').trim(),artist=(f.get('artist')||'').trim(),isrc=(f.get('isrc')||'').trim().toUpperCase();
 if(!title)throw new Error('Enter '+({track:'a track title',artist:'an artist name',album:'an album title'})[kind]+'.');
 if(isrc&&(kind!=='track'||!/^[A-Z]{2}[A-Z0-9]{3}[0-9]{7}$/.test(isrc)))throw new Error('Enter a valid 12-character track ISRC, or leave it empty.');
 const bytes=new TextEncoder().encode(JSON.stringify([kind,title.normalize('NFKC').toLowerCase(),artist.normalize('NFKC').toLowerCase()]));
 const digest=Array.from(new Uint8Array(await crypto.subtle.digest('SHA-256',bytes)),x=>x.toString(16).padStart(2,'0')).join('');
 const key=isrc?'isrc:'+isrc:'metadata:'+digest;
 const metadata={title,artist};if(isrc)metadata.isrc=isrc;
 const r=await api('/api/v1/favourites/sync','POST',{changes:[{key,kind,base_revision:0,deleted:false,metadata}]});
 const result=r.results[0];
 if(result.status==='conflict'){
  if(result.current&&result.current.deleted&&confirm('Restore this previously removed favourite?')){
   const restore=await api('/api/v1/favourites/sync','POST',{changes:[{key,kind,base_revision:result.current.revision,deleted:false,metadata}]});
   if(restore.results[0].status==='conflict')throw new Error('Changed on another device. Please refresh and retry.');
  }else throw new Error('A record with this key already exists. Refresh your library.');
 }
 e.target.reset();updateFavouriteFields();await loadFavourites();$('notice').textContent='Favourite saved.';
 }catch(err){report(err);}finally{button.disabled=false;}
};

function updateFavouriteFields(){
 const form=$('favourite-form'),kind=form.elements.kind.value;
 const label=({track:'Track title',artist:'Artist name',album:'Album title'})[kind];
 $('favourite-title-label').textContent=label;form.elements.title.placeholder=label;
 $('favourite-artist-field').hidden=kind==='artist';form.elements.artist.disabled=kind==='artist';
 $('favourite-isrc-field').hidden=kind!=='track';form.elements.isrc.disabled=kind!=='track';
}
$('favourite-form').elements.kind.addEventListener('change',updateFavouriteFields);
updateFavouriteFields();

let profileCursor=0,profileSelection=null,editingProfile=null;
function resetProfile(){
 editingProfile=null;$('profile-form').reset();configureProfile(null);$('profile-form-title').textContent='Create taste profile';$('profile-cancel').hidden=true;
}
function configureProfile(p){
 const f=$('profile-form').elements,legacy=p&&p.metadata?.schema_version===undefined;
 const v1=!p||p.metadata?.schema_version===1;
 $('profile-legacy-fields').hidden=!legacy;$('profile-rule-fields').hidden=!v1;
 f.genres.disabled=f.artists.disabled=!legacy;
 f.artist_rules.disabled=f.genre_rules.disabled=!v1;
 f.artist_rules.value=stringifyExact(p?.metadata?.artist_rules??[],true);
 f.genre_rules.value=stringifyExact(p?.metadata?.genre_rules??[],true);
 $('profile-rule-note').textContent='Artist IDs must be exact Tido IDs. Unknown existing rules must be retained unchanged and in relative order. No name-to-ID guessing.';
}
function editProfile(p,duplicate=false){
 if(unsafeNumber(p.metadata)||!validRevision(p.revision))throw new Error('This browser cannot safely edit numeric metadata in this profile.');
 if(quarantined(p)||p.metadata.schema_version!==undefined&&p.metadata.schema_version!==1)throw new Error('This profile is read-only.');
 if(duplicate&&p.metadata.schema_version===1)throw new Error('Create a new profile explicitly; opaque rules cannot be copied into new documents.');
 editingProfile=duplicate?{key:'profile:'+crypto.randomUUID(),revision:0,metadata:p.metadata}:p;
 configureProfile(p);
 const f=$('profile-form').elements;
 f.name.value=(typeof p.metadata.name==='string'?p.metadata.name:'')+(duplicate?' (copy)':'');
 f.genres.value=Array.isArray(p.metadata.genres)?p.metadata.genres.join(', '):'';
 f.artists.value=Array.isArray(p.metadata.artists)?p.metadata.artists.join(', '):'';
 f.notes.value=typeof p.metadata.notes==='string'?p.metadata.notes:'';
 $('profile-form-title').textContent=duplicate?'Duplicate taste profile':'Edit taste profile';$('profile-cancel').hidden=false;f.name.focus();
}
async function portableWrite(resource,change,original=null){
 const context=recoveryContext(),base=original?.metadata,local=change.metadata;
 for(let attempt=0;attempt<3;attempt++){
  assertRecoveryContext(context);
  const r=await api('/api/v1/'+resource+'/sync','POST',{changes:[change]});
  assertRecoveryContext(context);
  const result=r.results[0];if(result.status!=='conflict')return result;
  if(!base||change.deleted||!validRevision(result.current?.revision))throw new Error('Record changed. Refresh and review before retrying.');
  const merge=mergePortable(base,local,result.current);
  if(merge.blocked)throw new Error('Record deleted, quarantined or unsupported. Draft retained; no automatic restoration.');
  if(merge.conflicts)throw new Error('Conflicting fields: '+merge.conflicts.join(', ')+'. Your unsaved edits are retained. Export drafts or review the remote record before making a new edit.');
  change={...change,metadata:merge.metadata,base_revision:result.current.revision};
 }
 throw new Error('Record kept changing. Draft retained; refresh and review.');
}
async function profileWrite(change,original=null){return portableWrite('profiles',change,original);}
async function setActive(key){
 if(profileSelection&&quarantined(profileSelection))throw new Error('Selection is quarantined; operator repair required.');
 await profileWrite({key:'active',kind:'selection',base_revision:profileSelection?.revision||0,deleted:false,metadata:{...(profileSelection?.metadata||{}),profile_key:key}});
 await loadProfiles();
}
async function loadProfiles(more=false){
 const session=token,page=await api('/api/v1/profiles?after='+(more?profileCursor:0));
 if(!session||session!==token)return;
 profileSelection=page.selection;profileCursor=page.cursor;
 const active=profileSelection&&!quarantined(profileSelection)?profileSelection.metadata.profile_key:null;
 $('profile-count').textContent=page.count;$('profile-more').hidden=!page.has_more;$('profile-clear-active').hidden=!active;
 $('active-profile').textContent=profileSelection&&quarantined(profileSelection)?'Selection quarantined; operator repair required.':active?'An active profile is selected.':'No active profile selected.';
 const list=$('profile-list');if(!more)list.replaceChildren();
 for(const p of page.items){
  if(quarantined(p)){quarantineEntry(list,p,'profiles',loadProfiles);continue;}
  if(p.metadata.schema_version!==undefined&&p.metadata.schema_version!==1){entry(list,p.key,'Unsupported profile version · read-only');continue;}
  const actions=document.createElement('div');actions.className='profile-actions';
  const button=(name,fn)=>{const b=document.createElement('button');b.textContent=name;b.onclick=async()=>{b.disabled=true;try{await fn();}catch(e){report(e);}finally{b.disabled=false;}};actions.append(b);};
  button('Edit',()=>editProfile(p));if(p.metadata.schema_version===undefined){button('Duplicate',()=>editProfile(p,true));button('Convert to v1',async()=>{
 const context=recoveryContext();if(!confirm('Convert this legacy profile? Existing labels and metadata are preserved. No artist IDs will be guessed.'))return;assertRecoveryContext(context);
 const md=legacyConversion(p.metadata,true);await profileWrite({key:p.key,kind:'profile',base_revision:p.revision,deleted:false,metadata:md,convert_legacy:true});await loadProfiles();
 });}
  if(p.key!==active&&!(profileSelection&&quarantined(profileSelection)))button('Set active',()=>setActive(p.key));
  button('Remove',async()=>{if(confirm('Remove this profile?')){await profileWrite({key:p.key,kind:'profile',base_revision:p.revision,deleted:true,metadata:{}});if(editingProfile?.key===p.key)resetProfile();await loadProfiles();}});
  const genres=Array.isArray(p.metadata.genres)?p.metadata.genres.filter(x=>typeof x==='string').join(', '):'';
  entry(list,typeof p.metadata.name==='string'?p.metadata.name:p.key,(p.key===active?'Active · ':'')+(genres||(p.metadata.schema_version===1?'Versioned taste profile':'Legacy profile')),actions);
 }
 if(!page.count)list.textContent='No taste profiles yet.';
}
$('profile-form').onsubmit=async e=>{
 e.preventDefault();const b=e.target.querySelector('button');b.disabled=true;
 try{
 const f=new FormData(e.target),name=f.get('name').trim();
 if(!name)throw new Error('Enter a profile name.');
 const split=s=>s.split(',').map(x=>x.trim()).filter(Boolean);
 const old=editingProfile?.metadata;
 const metadata={...(old||{schema_version:1}),name};
 if(old&&old.schema_version===undefined){
  metadata.genres=split(f.get('genres'));metadata.artists=split(f.get('artists'));metadata.notes=f.get('notes');
 }else{
  for(const k of ['artist_rules','genre_rules']){
   const raw=f.get(k),original=stringifyExact(old?.[k]??[],true);
   if(!old||raw!==original){let parsed;try{parsed=parseExact(raw);}catch{throw new Error('Enter valid JSON arrays for profile rules.');}if(!Array.isArray(parsed))throw new Error('Rules must be JSON arrays.');metadata[k]=parsed;}
  }
  const initial=typeof old?.notes==='string'?old.notes:'';
  if(f.get('notes')!==initial)metadata.notes=f.get('notes');
 }
 if(unsafePortable(metadata))throw new Error('Reserved sensitive fields are not allowed.');
 await profileWrite({key:editingProfile?.key||'profile:'+crypto.randomUUID(),kind:'profile',base_revision:editingProfile?.revision||0,deleted:false,metadata},editingProfile?.revision?editingProfile:null);
 resetProfile();await loadProfiles();$('notice').textContent='Taste profile saved.';
 }catch(err){report(err);}finally{b.disabled=false;}
};
$('profile-cancel').onclick=resetProfile;
$('profile-refresh').onclick=()=>loadProfiles().catch(report);
$('profile-more').onclick=()=>loadProfiles(true).catch(report);
$('profile-clear-active').onclick=()=>setActive(null).catch(report);

function beginAuth(){operationEpoch++;return ++authAttempt;}
function currentAuth(attempt){return attempt===authAttempt;}
async function restoreSession(attempt=beginAuth(),expected=null){
 const next=await api('/api/v1/me');
 if(!currentAuth(attempt))return;
 if(expected&&(next.id!==expected.user_id||next.device_id!==expected.device_id))throw new Error('Browser login changed in another tab. Sign in again.');
 if(me&&(me.id!==next.id||token!==next.device_id)){stashDrafts();clearSession();attempt=beginAuth();}
 me=next;token=next.device_id;operationEpoch++;
 $('auth').hidden=true;$('dashboard').hidden=false;$('logout').hidden=false;
 $('account').textContent=me.username;$('welcome').textContent='Welcome back, '+me.username+'.';
 document.querySelectorAll('.admin').forEach(el=>el.hidden=me.role!=='admin');
 $('user-metric').hidden=me.role!=='admin';updateDraftNotice();view('overview');try{await refresh();}catch(e){if(currentAuth(attempt))throw e;}
}
async function loadDevices(){
 const session=token,devices=await api('/api/v1/devices');if(!session||token!==session)return;
 const inactive=d=>!!d.revoked_at||d.expired;
 $('device-count').textContent=devices.filter(d=>!inactive(d)).length;
 const list=$('device-list');list.replaceChildren();
 const shown=devices.filter(d=>$('show-inactive').checked||!inactive(d));
 shown.sort((a,b)=>Number(b.id===me.device_id)-Number(a.id===me.device_id)||Number(inactive(a))-Number(inactive(b)));
 $('clear-inactive').disabled=!devices.some(inactive);
 $('revoke-others').disabled=!devices.some(d=>!inactive(d)&&d.id!==me.device_id);
 for(const d of shown){
  let b;if(!inactive(d)&&d.id!==me.device_id){b=document.createElement('button');b.textContent='Revoke';b.onclick=async()=>{if(!confirm('Revoke this device?'))return;try{await api('/api/v1/devices/'+encodeURIComponent(d.id),'DELETE');await loadDevices();}catch(e){report(e);}};}
  entry(list,d.name,(d.id===me.device_id?'Current session · ':'')+(d.session_kind==='browser'?'Browser':'Application')+' · '+(d.revoked_at?'Revoked':d.expired?'Expired':'Active')+' · Last activity: '+(d.last_seen_at||d.created_at),b);
  if(d.id===me.device_id)list.lastElementChild.classList.add('current-device');
 }
 if(!shown.length)list.textContent='No devices to display.';
}
$('show-inactive').onchange=()=>loadDevices().catch(report);
$('clear-inactive').onclick=async()=>{if(!confirm('Permanently remove revoked and expired session records?'))return;try{await api('/api/v1/devices/inactive','DELETE');await loadDevices();}catch(e){report(e);}};
$('revoke-others').onclick=async()=>{if(!confirm('Sign out every other browser and application session?'))return;try{await api('/api/v1/devices/revoke-others','POST');await loadDevices();}catch(e){report(e);}};


let playlistDraft=null,settingsRecord=null,libraryLoad=0;
function resetPlaylist(){
 playlistDraft={key:'playlist:'+crypto.randomUUID(),revision:0,metadata:{tracks:[]}};
 $('playlist-form').reset();$('playlist-editor-title').textContent='Create playlist';$('playlist-tracks').replaceChildren();$('playlist-picker').hidden=true;$('playlist-favourite-select').replaceChildren();
}
function resetLibrary(){settingsDirty=false;settingsChanged.clear();libraryLoad++;settingsRecord=null;resetPlaylist();$('playlist-list').replaceChildren();$('settings-form').reset();$('settings-quarantine').replaceChildren();}
function captureTracks(){
 return Array.from($('playlist-tracks').children).map(row=>({...row.track,title:row.querySelector('[data-title]').value.trim(),artist:row.querySelector('[data-artist]').value.trim()}));
}
function renderTracks(tracks){
 const root=$('playlist-tracks');root.replaceChildren();
 tracks.forEach((track,i)=>{
  const row=document.createElement('div');row.className='playlist-track';row.track=track;
  const title=document.createElement('input');title.dataset.title='';title.placeholder='Track title';title.setAttribute('aria-label','Track title');title.required=true;title.maxLength=512;title.value=track.title||'';
  const artist=document.createElement('input');artist.dataset.artist='';artist.placeholder='Artist';artist.setAttribute('aria-label','Artist');artist.maxLength=512;artist.value=track.artist||'';
  const controls=document.createElement('div');controls.className='profile-actions';
  for(const [label,delta] of [['↑',-1],['↓',1],['Remove',0]]){
   const b=document.createElement('button');b.type='button';b.textContent=label;b.setAttribute('aria-label',delta<0?'Move up':delta>0?'Move down':'Remove track');b.disabled=delta!==0&&(i+delta<0||i+delta>=tracks.length);
   b.onclick=()=>{const next=captureTracks();if(delta===0)next.splice(i,1);else [next[i],next[i+delta]]=[next[i+delta],next[i]];renderTracks(next);};controls.append(b);
  }
  row.append(title,artist,controls);root.append(row);
 });
}
function editPlaylist(p,duplicate=false){
 playlistDraft={key:duplicate?'playlist:'+crypto.randomUUID():p.key,revision:duplicate?0:p.revision,metadata:cloneExact(p.metadata)};
 const f=$('playlist-form').elements;f.name.value=p.metadata.name+(duplicate?' (copy)':'');f.description.value=p.metadata.description||'';
 $('playlist-editor-title').textContent=duplicate?'Duplicate playlist':'Edit playlist';renderTracks(playlistDraft.metadata.tracks);f.name.focus();
}
async function libraryWrite(change,original=null){return portableWrite('library',change,original);}
async function loadLibrary(){
 const session=token,request=++libraryLoad;let cursor=0,items=[];
 do{const p=await api('/api/v1/library?after='+cursor);if(!session||session!==token||request!==libraryLoad)return;items.push(...p.items);cursor=p.cursor;if(!p.has_more)break;}while(true);
 const root=$('playlist-list');root.replaceChildren();const playlists=items.filter(x=>x.kind==='playlist');
 for(const p of playlists){
  if(quarantined(p)){quarantineEntry(root,p);continue;}
  const actions=document.createElement('div');actions.className='profile-actions';
  for(const [label,fn] of [['Edit',()=>editPlaylist(p)],['Duplicate',()=>editPlaylist(p,true)],['Remove',async()=>{if(confirm('Remove this playlist?')){await libraryWrite({key:p.key,kind:'playlist',base_revision:p.revision,deleted:true,metadata:{}});if(playlistDraft?.key===p.key)resetPlaylist();await loadLibrary();}}]]){
   const b=document.createElement('button');b.textContent=label;b.onclick=async()=>{try{await fn();}catch(e){report(e);}};actions.append(b);
  }
  entry(root,p.metadata.name,p.metadata.tracks.length+' tracks',actions);
 }
 if(!playlists.length)root.textContent='No playlists yet.';
 const next=items.find(x=>x.key==='settings')||null;
 // Do not overwrite an unsaved settings form on unrelated refreshes.
 if(!settingsDirty){settingsRecord=next;renderSettings();}
}
function legacyConversion(old,profile){
 if(!old||old.schema_version!==undefined||unsafePortable(old))throw new Error('Legacy conversion is unavailable.');
 const md=cloneExact(old);const additions=profile?['schema_version','artist_rules','genre_rules','legacy_artist_labels','legacy_genre_labels']:['schema_version','provider_preference','quality_intent'];
 if(additions.some(k=>Object.hasOwn(old,k)))throw new Error('Legacy fields overlap v1 fields; explicit manual repair is required.');
 md.schema_version=1;
 if(profile){md.artist_rules=[];md.genre_rules=[];for(const [source,target] of [['artists','legacy_artist_labels'],['genres','legacy_genre_labels']])if(Array.isArray(old[source])&&old[source].every(x=>typeof x==='string'))md[target]=cloneExact(old[source]);}
 return md;
}
let settingsDirty=false;const settingsChanged=new Set();
const providers=['automatic','tido'],qualities=['automatic','data_saver','standard','lossless_preferred','hires_preferred','immersive_preferred'];
function options(select,values,current){
 select.replaceChildren();for(const v of values){const o=document.createElement('option');o.value=v;o.textContent=v?v.replaceAll('_',' '):'Use local default (unset)';select.append(o);}
 if(current!==undefined&&!values.includes(current)){const o=document.createElement('option');o.value='__unsupported__';o.textContent='Unsupported existing value (preserved)';select.append(o);select.value=o.value;}
 else select.value=current??'';
}
function renderSettings(){
 const f=$('settings-form').elements,md=settingsRecord?.metadata;
 const blocked=!!settingsRecord&&(quarantined(settingsRecord)||unsafeNumber(md)||!validRevision(settingsRecord.revision)||(md.schema_version!==undefined&&md.schema_version!==1));
 const legacy=!!settingsRecord&&!blocked&&md.schema_version===undefined;
 $('settings-quarantine').replaceChildren();
 if(settingsRecord&&quarantined(settingsRecord))quarantineEntry($('settings-quarantine'),settingsRecord,'library',loadLibrary);
 $('settings-convert').hidden=!legacy;
 $('settings-mode').textContent=blocked?'Read-only preferences.':legacy?'Legacy preferences; conversion requires a separate explicit workflow.':'Portable intent only; actual playback quality depends on client capabilities.';
 f.provider.disabled=f.quality.disabled=blocked;$('settings-form').querySelector('[type=submit]').disabled=blocked;
 options(f.provider,legacy?['','eclipsemusic','tido']:['',...providers],blocked?undefined:md?.[legacy?'provider':'provider_preference']);
 options(f.quality,legacy?['','stereo','lossless','atmos']:['',...qualities],blocked?undefined:md?.[legacy?'quality':'quality_intent']);
 settingsChanged.clear();
}
$('settings-form').onchange=e=>{settingsDirty=true;if(['provider','quality'].includes(e.target.name))settingsChanged.add(e.target.name);};
$('playlist-add-track').onclick=()=>{const tracks=captureTracks();if(tracks.length>=10000)return report(new Error('Maximum 10000 tracks per playlist.'));tracks.push({id:crypto.randomUUID(),title:'',artist:''});renderTracks(tracks);};
$('playlist-add-favourite').onclick=async()=>{
 const session=token;try{let cursor=0,tracks=[];do{const page=await api('/api/v1/favourites?after='+cursor);if(session!==token)return;tracks.push(...page.items.filter(x=>x.kind==='track'&&!quarantined(x)));cursor=page.cursor;if(!page.has_more)break;}while(true);
 const select=$('playlist-favourite-select');select.replaceChildren();for(const track of tracks){const o=document.createElement('option');o.textContent=[track.metadata.title,track.metadata.artist].filter(Boolean).join(' · ');o.track=track;select.append(o);}$('playlist-picker').hidden=false;$('playlist-pick').disabled=!tracks.length;if(!tracks.length)$('notice').textContent='No favourite tracks yet.';}catch(e){report(e);}
};
$('playlist-pick').onclick=()=>{const f=$('playlist-favourite-select').selectedOptions[0]?.track;if(!f)return;const tracks=captureTracks();if(tracks.length>=10000)return report(new Error('Maximum 10000 tracks per playlist.'));tracks.push({...f.metadata,id:crypto.randomUUID(),favourite_key:f.key});renderTracks(tracks);$('playlist-picker').hidden=true;};
$('playlist-cancel').onclick=resetPlaylist;
$('playlist-form').onsubmit=async e=>{e.preventDefault();const b=e.target.querySelector('[type=submit]');b.disabled=true;try{const f=new FormData(e.target),name=f.get('name').trim();const tracks=captureTracks();if(!name||tracks.some(t=>!t.title))throw new Error('Enter a playlist name and all track titles.');const metadata={...playlistDraft.metadata,name,description:f.get('description'),tracks};await libraryWrite({key:playlistDraft.key,kind:'playlist',base_revision:playlistDraft.revision,deleted:false,metadata});resetPlaylist();await loadLibrary();$('notice').textContent='Playlist saved.';}catch(e){report(e);}finally{b.disabled=false;}};
$('settings-form').onsubmit=async e=>{e.preventDefault();const b=e.target.querySelector('[type=submit]');b.disabled=true;try{const f=new FormData(e.target);if(settingsRecord&&quarantined(settingsRecord))throw new Error('Preferences are quarantined.');const md=settingsRecord?.metadata;if(md&&md.schema_version!==undefined&&md.schema_version!==1)throw new Error('Unsupported preferences version.');const legacy=md&&md.schema_version===undefined;const metadata={...(md||{schema_version:1})};for(const name of settingsChanged){const v=f.get(name);if(v==='__unsupported__')continue;const k=legacy?name:name==='provider'?'provider_preference':'quality_intent';if(v==='')delete metadata[k];else metadata[k]=v;}if(unsafePortable(metadata))throw new Error('Reserved sensitive fields are not allowed.');await libraryWrite({key:'settings',kind:'preferences',base_revision:settingsRecord?.revision||0,deleted:false,metadata},settingsRecord);settingsDirty=false;settingsChanged.clear();await loadLibrary();$('notice').textContent='Preferences saved.';}catch(e){report(e);}finally{b.disabled=false;}};
$('settings-convert').onclick=async()=>{
 try{if(settingsDirty)throw new Error('Save or discard unsaved edits before conversion.');const r=settingsRecord,context=recoveryContext();
 if(!r||!confirm('Convert legacy preferences? Existing values are preserved but not mapped automatically. Select new portable intents afterward.'))return;
 assertRecoveryContext(context);await libraryWrite({key:'settings',kind:'preferences',base_revision:r.revision,deleted:false,metadata:legacyConversion(r.metadata,false),convert_legacy:true});await loadLibrary();
 }catch(e){report(e);}
};
$('settings-refresh').onclick=()=>{if(settingsDirty&&!confirm('Discard unsaved preferences?'))return;settingsDirty=false;loadLibrary().catch(report);};
$('library-refresh').onclick=()=>loadLibrary().catch(report);
resetPlaylist();resetProfile();
{const attempt=beginAuth();restoreSession(attempt).catch(e=>{if(currentAuth(attempt)&&e.status!==401)report(e);});}

async function exportPersonal(){
 const context=recoveryContext();assertRecoveryContext(context);
 if(!context.owner||!context.session||datasetFrozen)throw new Error('Sign in to an unfrozen dataset before exporting.');
 const pinned=await pinnedDataset();assertRecoveryContext(context);
 const r=await fetch('/api/v1/export',{headers:{'X-GrooveDL-Web':'1','X-GrooveDL-Account':context.owner,'X-GrooveDL-Deployment':pinned.deployment_id,'X-GrooveDL-Generation':pinned.generation},credentials:'same-origin',cache:'no-store'});
 assertRecoveryContext(context);
 if(r.status===401){const e=new Error('Session expired.');e.status=401;throw e;}
 if(r.headers.get('X-GrooveDL-Deployment')!==pinned.deployment_id||r.headers.get('X-GrooveDL-Generation')!==pinned.generation)throw freezeDataset();
 if(!r.ok){const payload=await r.json().catch(()=>null);assertRecoveryContext(context);if(payload?.error?.code==='account_changed'){operationEpoch++;const e=new Error('Account changed. Sign in again.');e.status=401;throw e;}const e=new Error('Export failed ('+r.status+')');e.status=r.status;throw e;}
 const blob=await r.blob();assertRecoveryContext(context);
 if(datasetFrozen)throw resetError();
 const url=URL.createObjectURL(blob);const anchor=document.createElement('a');anchor.href=url;anchor.download='groovedl-library.json';
 assertRecoveryContext(context);anchor.click();setTimeout(()=>URL.revokeObjectURL(url),1000);
 $('notice').textContent='Library export prepared.';
}
$('personal-export').onclick=async()=>{
 const b=$('personal-export');b.disabled=true;try{await exportPersonal();}catch(e){report(e);}finally{b.disabled=false;}
};

let youtubeDraft=[],youtubeGeneration=0;
function resetYoutube(){youtubeGeneration++;youtubeDraft=[];$('youtube-files').value='';$('youtube-results').replaceChildren();$('youtube-progress').textContent='';$('youtube-save').hidden=true;}
async function hashText(s){return Array.from(new Uint8Array(await crypto.subtle.digest('SHA-256',new TextEncoder().encode(s))),x=>x.toString(16).padStart(2,'0')).join('');}
$('youtube-files').onchange=()=>{youtubeGeneration++;youtubeDraft=[];$('youtube-results').replaceChildren();$('youtube-save').hidden=true;};
$('youtube-preview').onclick=async()=>{
 const generation=++youtubeGeneration,session=token,b=$('youtube-preview');b.disabled=true;$('youtube-save').hidden=true;youtubeDraft=[];$('youtube-results').replaceChildren();
 const current=()=>generation===youtubeGeneration&&session===token;
 try{
 const files=Array.from($('youtube-files').files);if(!files.length||files.length>100)throw new Error('Select 1–100 playlist CSV files.');
 const drafts=[];for(let i=0;i<files.length;i++){
  const f=files[i];if(f.size>1024*1024)throw new Error('CSV exceeds 1 MiB: '+f.name);
  $('youtube-progress').textContent='Reading '+(i+1)+' / '+files.length+': '+f.name;
  const p=await api('/api/v1/import/youtube/preview','POST',{filename:f.name,csv:await f.text()});if(!current())return;drafts.push(p);
 }
 const ids=[...new Set(drafts.flatMap(p=>p.tracks.map(t=>t.youtube_id)))];const resolved=await lookupLocal(ids, current);if(!current())return;const missing=ids.filter(id=>!resolved[id]);let warning='';
 if(me.role==='admin'&&$('youtube-resolve').checked){
  for(let i=0;i<missing.length;i+=50){
   $('youtube-progress').textContent='Resolving metadata '+Math.min(i+50,missing.length)+' / '+missing.length;
   try{const r=await api('/api/v1/import/youtube/resolve','POST',{ids:missing.slice(i,i+50)});if(!current())return;if(!r.configured){warning='No API key configured. IDs will be preserved.';break;}Object.assign(resolved,r.items);}
   catch(e){if(e.status===401)throw e;warning='Metadata lookup stopped. Unresolved IDs will be preserved.';break;}
  }
 }
 if(!current())return;
 youtubeDraft=drafts.map(p=>({...p,tracks:p.tracks.map((t,i)=>({...t,id:'entry-'+i,title:resolved[t.youtube_id]?.title||'YouTube: '+t.youtube_id,artist:resolved[t.youtube_id]?.artist||'',album:resolved[t.youtube_id]?.album||'',artists:resolved[t.youtube_id]?.artists||[],metadata_source:resolved[t.youtube_id]?.metadata_source||'youtube_api',youtube_channel:resolved[t.youtube_id]?.channel||'',metadata_resolved:!!resolved[t.youtube_id]}))}));
 for(const p of youtubeDraft){entry($('youtube-results'),p.name,p.tracks.length+' entries · '+p.unique_count+' unique IDs · '+p.tracks.filter(t=>t.metadata_resolved).length+' resolved');}
 $('youtube-progress').textContent=ids.length+' distinct video IDs across '+drafts.length+' files. '+warning;
 $('youtube-save').hidden=false;
 }catch(e){if(current())report(e);}finally{b.disabled=false;}
};
$('youtube-save').onclick=async()=>{
 const b=$('youtube-save'),preview=$('youtube-preview'),session=token,generation=youtubeGeneration;const current=()=>session===token&&generation===youtubeGeneration;const draft=youtubeDraft;const destination=$('youtube-destination').value;b.disabled=true;preview.disabled=true;$('youtube-files').disabled=true;let saved=0,skipped=0;
 try{
 if(!draft.length)return;
 if(destination==='playlist'){
  for(const p of draft){if(!current())return;
   const key='youtube-playlist:'+await hashText(JSON.stringify([p.name,p.tracks.map(t=>t.youtube_id)]));
   if(!current())return;
   const r=await api('/api/v1/library/sync','POST',{changes:[{key,kind:'playlist',base_revision:0,deleted:false,metadata:{name:p.name,description:'Imported from YouTube Music Takeout',tracks:p.tracks}}]});
   if(r.results[0].status==='applied')saved++;else skipped++;
   if(current())$('youtube-progress').textContent='Saving playlists: '+(saved+skipped)+' / '+draft.length;
  }
 }else{
  const tracks=[...new Map(draft.flatMap(p=>p.tracks).map(t=>[t.youtube_id,t])).values()];
  for(let i=0;i<tracks.length;i+=100){if(!current())return;
   const changes=tracks.slice(i,i+100).map(t=>({key:'youtube:'+t.youtube_id,kind:'track',base_revision:0,deleted:false,metadata:{title:t.title,artist:t.artist,youtube_id:t.youtube_id,youtube_channel:t.youtube_channel,album:t.album,artists:t.artists,metadata_resolved:t.metadata_resolved}}));
   const r=await api('/api/v1/favourites/sync','POST',{changes});for(const result of r.results){if(result.status==='applied')saved++;else skipped++;}
   if(current())$('youtube-progress').textContent='Saving favourites: '+(saved+skipped)+' / '+tracks.length;
  }
 }
 if(!current())return;
 $('youtube-progress').textContent='Imported '+saved+' '+destination+' records; '+skipped+' already existing or conflicting records skipped.';$('youtube-save').hidden=true;await loadFavourites();await loadLibrary();
 }catch(e){if(current()){$('youtube-progress').textContent='Stopped after '+saved+' saved and '+skipped+' skipped. Retry safely.';report(e);}}finally{b.disabled=false;preview.disabled=false;$('youtube-files').disabled=false;}
};

let songDraft=[],songCursor=0,songQuery='',songGeneration=0;
function resetSongs(){$('enrich-music').checked=false;$('enrich-limit').value='25';$('enrich-status').textContent='';$('enrich-api').checked=false;songGeneration++;songDraft=[];songCursor=0;songQuery='';$('song-file').value='';$('song-import').hidden=true;$('song-progress').textContent='';$('song-list').replaceChildren();$('song-search').value='';$('song-count').textContent='';$('song-more').hidden=true;}
async function lookupLocal(ids,current){
 const result=Object.create(null);
 for(let i=0;i<ids.length;i+=500){if(!current())return result;const p=await api('/api/v1/import/youtube/local','POST',{ids:ids.slice(i,i+500)});Object.assign(result,p.items);}
 return result;
}
async function loadSongs(more=false){
 const session=token,query=songQuery;
 const p=await api('/api/v1/songs?after='+(more?songCursor:0)+'&q='+encodeURIComponent(query));
 if(!session||session!==token||query!==songQuery)return;
 const root=$('song-list');if(!more)root.replaceChildren();songCursor=p.cursor;$('song-count').textContent=p.count+' songs';$('song-more').hidden=!p.has_more;
 for(const s of p.items){if(quarantined(s)){quarantineEntry(root,s);continue;}const m=s.metadata;entry(root,m.title,[m.artist,m.album].filter(Boolean).join(' · '));}
}
$('song-search-form').onsubmit=e=>{e.preventDefault();songQuery=$('song-search').value.trim();loadSongs().catch(report);};
$('song-more').onclick=()=>loadSongs(true).catch(report);
$('song-file').onchange=()=>{songGeneration++;songDraft=[];$('song-import').hidden=true;};
$('song-preview').onclick=async()=>{
 const session=token,generation=++songGeneration,b=$('song-preview');b.disabled=true;$('song-import').hidden=true;songDraft=[];
 try{const f=$('song-file').files[0];if(!f||f.size>4*1024*1024)throw new Error('Choose a music library CSV up to 4 MiB.');
 const p=await api('/api/v1/import/youtube/songs','POST',{filename:f.name,csv:await f.text()});
 if(session!==token||generation!==songGeneration)return;songDraft=p.tracks;
 $('song-progress').textContent=p.tracks.length+' unique songs · '+p.duplicates+' duplicate rows · '+p.tracks.filter(t=>!t.metadata_resolved).length+' missing titles';$('song-import').hidden=!songDraft.length;
 }catch(e){if(session===token)report(e);}finally{b.disabled=false;}
};
$('song-import').onclick=async()=>{
 const session=token,generation=songGeneration,draft=songDraft,b=$('song-import');b.disabled=true;$('song-file').disabled=true;$('song-preview').disabled=true;let saved=0,skipped=0;
 try{for(let i=0;i<draft.length;i+=100){
 if(session!==token||generation!==songGeneration)return;
 const changes=draft.slice(i,i+100).map(m=>({key:'youtube:'+m.youtube_id,kind:'track',base_revision:0,deleted:false,metadata:m}));
 const r=await api('/api/v1/songs/sync','POST',{changes});
 for(const x of r.results){if(x.status==='applied')saved++;else skipped++;}
 if(session===token)$('song-progress').textContent='Imported '+saved+' · skipped '+skipped+' / '+draft.length;
 }if(session===token){$('song-import').hidden=true;await loadSongs();}
 }catch(e){if(session===token)report(e);}finally{b.disabled=false;$('song-file').disabled=false;$('song-preview').disabled=false;}
};
function enrichmentId(t,key=''){
 const id=t.youtube_id||(key.startsWith('youtube:')?key.slice(8):'');
 return typeof id==='string'&&/^[A-Za-z0-9_-]{11}$/.test(id)?id:null;
}
function missingTitle(t,id){return !t.title||t.title==='YouTube: '+id;}
function needsEnrichment(t,id){return missingTitle(t,id)||!t.artist||!t.album;}
function mergeEnrichment(t,id,m){
 if(!m)return t;
 const next={...t};
 if(missingTitle(t,id)&&m.title){next.title=m.title;next.metadata_resolved=true;}
 if(!t.artist&&m.artist)next.artist=m.artist;
 if(!t.album&&m.album)next.album=m.album;
 if((!Array.isArray(t.artists)||!t.artists.length)&&Array.isArray(m.artists)&&m.artists.length)next.artists=m.artists;
 if(!t.youtube_channel&&m.channel)next.youtube_channel=m.channel;
 return next;
}
$('song-enrich').onclick=async()=>{
 const session=token,b=$('song-enrich'),status=$('enrich-status');b.disabled=true;
 const current=()=>session&&session===token;
 let favourites=0,entries=0,conflicts=0,missing=0,noId=0,partial=0,warning='';
 const summary=()=> 'Enriched '+favourites+' favourites and '+entries+' playlist entries; '+conflicts+' conflicts skipped; '+missing+' unmatched entries; '+partial+' still missing metadata; '+noId+' without YouTube IDs.'+(warning?' '+warning:'');
 try{
  // Snapshot keys and revisions before writes so updated records cannot reappear during pagination.
  const records=[];
  for(const [path,kind] of [['/api/v1/favourites','favourite'],['/api/v1/library','playlist']]){
   let cursor=0;
   do{const page=await api(path+'?after='+cursor);if(!current())return;
    for(const p of page.items){if(kind==='favourite'?p.kind==='track':p.kind==='playlist')records.push({kind,p});}
    cursor=page.cursor;if(!page.has_more)break;
   }while(current());
  }
  const candidates=new Map(), titleIds=new Set();
  for(const {kind,p} of records){
   if(quarantined(p))continue;
   for(const t of kind==='favourite'?[p.metadata]:p.metadata.tracks){
    const id=enrichmentId(t,kind==='favourite'?p.key:'');
    if(!id){if(!t.artist||!t.album)noId++;continue;}
    if(!needsEnrichment(t,id))continue;
    candidates.set(id,true);if(missingTitle(t,id))titleIds.add(id);
   }
  }
  status.textContent='Looking up '+candidates.size+' distinct video IDs in your music library…';
  const local=await lookupLocal([...candidates.keys()],current);if(!current())return;
  let advancedAttempted=0,advancedCached=0;
  if(me.role==='admin'&&$('enrich-music').checked){
   const ids=[...candidates.keys()].filter(id=>!local[id]?.artist||!local[id]?.album);
   const limit=Number($('enrich-limit').value)||25;
   // Cache hits do not consume the requested network budget.
   for(let i=0;i<ids.length&&advancedAttempted<limit;i+=5){
    if(!current())return;
    const batch=ids.slice(i,i+Math.min(5,limit-advancedAttempted));
    if(batch.length<5&&i+batch.length<ids.length){/* next run can continue */}
    status.textContent='YouTube Music: '+advancedAttempted+' network requests · '+advancedCached+' cached · '+i+' / '+ids.length+' IDs scanned';
    try{
     const res=await api('/api/v1/import/youtube/music','POST',{ids:batch});if(!current())return;
     advancedAttempted+=res.attempted;advancedCached+=res.cached;
     for(const [id,m] of Object.entries(res.items)){const old=local[id]||{};local[id]={...m,...old,title:old.title||m.title,artist:old.artist||m.artist,album:old.album||m.album,artists:old.artists?.length?old.artists:m.artists};}
     if(res.warning){warning=res.warning;break;}
    }catch(e){if(e.status===401)throw e;warning='YouTube Music lookup stopped; retry later.';break;}
   }
   warning+=' YouTube Music: '+advancedAttempted+' requests, '+advancedCached+' cache hits.';
  }
  const unresolved=[...titleIds].filter(id=>!local[id]?.title);
  if(me.role==='admin'&&$('enrich-api').checked){
   for(let i=0;i<unresolved.length;i+=50){
    if(!current())return;
    status.textContent='Resolving missing titles '+Math.min(i+50,unresolved.length)+' / '+unresolved.length;
    try{const res=await api('/api/v1/import/youtube/resolve','POST',{ids:unresolved.slice(i,i+50)});if(!current())return;
     if(!res.configured){warning+=' YouTube API key not configured.';break;}Object.assign(local,res.items);
    }catch(e){if(e.status===401)throw e;warning+=' YouTube API lookup stopped; local results retained.';break;}
   }
  }
  function enrich(t,key){
   const id=enrichmentId(t,key);if(!id||!needsEnrichment(t,id))return t;
   const m=local[id];if(!m){missing++;partial++;return t;}
   const next=mergeEnrichment(t,id,m);if(needsEnrichment(next,id))partial++;
   return next;
  }
  const pending=[];
  for(const {kind,p} of records){
   if(!current())return;
   if(kind==='favourite'){
    if(quarantined(p))continue;
    const metadata=enrich(p.metadata,p.key);
    if(!equalExact(metadata,p.metadata)){
     if(new TextEncoder().encode(stringifyExact(metadata)).length>8192){partial++;continue;}
     pending.push({key:p.key,kind:'track',base_revision:p.revision,deleted:false,metadata});
    }
   }else{
    if(quarantined(p))continue;
    let count=0;const tracks=p.metadata.tracks.map(t=>{const n=enrich(t,'');if(!equalExact(t,n))count++;return n;});
    if(count){
     const metadata={...p.metadata,tracks};
     if(new TextEncoder().encode(stringifyExact(metadata)).length>8*1024*1024){partial+=count;continue;}
     const res=await api('/api/v1/library/sync','POST',{changes:[{key:p.key,kind:'playlist',base_revision:p.revision,deleted:false,metadata}]});
     if(!current())return;
     if(res.results[0].status==='applied')entries+=count;else if(res.results[0].status==='conflict')conflicts++;
     status.textContent=summary();
    }
   }
  }
  for(let i=0;i<pending.length;i+=100){
   if(!current())return;
   const res=await api('/api/v1/favourites/sync','POST',{changes:pending.slice(i,i+100)});
   if(!current())return;
   for(const result of res.results){if(result.status==='applied')favourites++;else if(result.status==='conflict')conflicts++;}
   status.textContent=summary();
  }
  if(current()){status.textContent=summary();await loadFavourites();await loadLibrary();}
 }catch(e){if(current()){status.textContent=summary()+' Enrichment stopped; rerun safely.';report(e);}}finally{b.disabled=false;}
};
