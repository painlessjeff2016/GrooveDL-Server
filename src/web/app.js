'use strict';
const $=id=>document.getElementById(id);
let token='', me=null, registering=false, favouriteCursor=0;
async function api(path,method='GET',data){
 const headers={'X-GrooveDL-Web':'1'};
 if(data!==undefined)headers['Content-Type']='application/json';
 const r=await fetch(path,{method,headers,body:data===undefined?undefined:JSON.stringify(data),cache:'no-store',credentials:'same-origin'});
 if(!r.ok){const e=new Error(({400:'Invalid input',401:'Invalid credentials or expired session',403:'Access denied or invalid invitation',404:'Not found',409:'Account already exists',429:'Too many requests'})[r.status]||'Request failed ('+r.status+')');e.status=r.status;throw e;}
 return r.json();
}
function entry(parent,title,detail,action){
 const row=document.createElement('div');row.className='entry';const text=document.createElement('div');const strong=document.createElement('strong');strong.textContent=title;const small=document.createElement('small');small.textContent=detail;text.append(strong,small);row.append(text);if(action)row.append(action);parent.append(row);
}
function clearSession(){$('show-inactive').checked=false;resetProfile();profileCursor=0;profileSelection=null;$('profile-list').replaceChildren();$('profile-count').textContent='—';$('active-profile').textContent='';$('profile-more').hidden=true;$('profile-clear-active').hidden=true;$('favourite-list').replaceChildren();$('favourite-count').textContent='—';$('favourite-form').reset();updateFavouriteFields();$('favourite-more').hidden=true;favouriteCursor=0;token='';me=null;$('dashboard').hidden=true;$('auth').hidden=false;$('logout').hidden=true;$('account').textContent='';$('invite-code').value='';$('invite-output').hidden=true;$('device-list').replaceChildren();$('user-list').replaceChildren();$('user-count').textContent='—';$('device-count').textContent='—';document.querySelectorAll('.admin').forEach(e=>e.hidden=true);}
function report(e){if(e.status===401){clearSession();$('auth-error').textContent=e.message;}else $('notice').textContent=e.message;}
async function refresh(){
 await loadFavourites();
 await loadProfiles();
 await loadDevices();
 if(me.role==='admin'){const users=await api('/api/v1/users');$('user-count').textContent=users.length;$('user-list').replaceChildren();for(const u of users)entry($('user-list'),u.username,u.role+' · '+u.created_at);}
 try{const h=await api('/health');$('health').textContent='● Operational · v'+h.version+' · SQLite';$('health').className='good';}catch(e){$('health').textContent='Health check failed';$('health').className='';}
}
function view(name){if(!me||(['users','invites'].includes(name)&&me.role!=='admin'))return;for(const v of ['overview','devices','users','invites','favourites','profiles'])$(v).hidden=v!==name;document.querySelectorAll('[data-view]').forEach(b=>b.classList.toggle('active',b.dataset.view===name));$('heading').textContent=({overview:'Overview',devices:'My devices',users:'Users',invites:'Invitations',favourites:'Favourites',profiles:'Taste profiles'})[name];$('notice').textContent='';if(name==='favourites')loadFavourites().catch(report);if(name==='profiles')loadProfiles().catch(report);if(name==='devices')loadDevices().catch(report);}
$('switch').onclick=()=>{registering=!registering;$('auth-title').textContent=registering?'Create account':'Welcome back';$('submit').textContent=registering?'Register':'Sign in';$('switch').textContent=registering?'Already registered? Sign in':'Have an invitation? Register';$('invite-field').hidden=!registering;$('login').elements.invitation.required=registering;$('login').elements.password.autocomplete=registering?'new-password':'current-password';$('auth-error').textContent='';};
$('login').onsubmit=async e=>{e.preventDefault();$('submit').disabled=true;$('auth-error').textContent='';try{const f=new FormData(e.target);const data={username:f.get('username'),password:f.get('password'),device:'Web dashboard'};if(registering)data.invitation=f.get('invitation');await api('/api/v1/web/'+(registering?'register':'login'),'POST',data);e.target.reset();await restoreSession();}catch(err){if(me){report(err);}else{clearSession();$('auth-error').textContent=err.message;}}finally{$('submit').disabled=false;}};
document.querySelectorAll('[data-view]').forEach(b=>b.onclick=()=>view(b.dataset.view));
$('logout').onclick=async()=>{try{await api('/api/v1/web/logout','POST');clearSession();}catch(e){report(e);}};
$('create-invite').onclick=async()=>{const b=$('create-invite');b.disabled=true;try{const r=await api('/api/v1/invitations','POST');$('invite-code').value=r.invitation;$('invite-output').hidden=false;}catch(e){report(e);}finally{b.disabled=false;}};
$('copy-invite').onclick=async()=>{try{await navigator.clipboard.writeText($('invite-code').value);$('notice').textContent='Invitation copied.';}catch{ $('invite-code').select();$('notice').textContent='Copy the selected code manually.';}};

async function loadFavourites(more=false){
 const session=token;
 const page=await api('/api/v1/favourites?after='+(more?favouriteCursor:0));
 if(!session||session!==token)return;
 const list=$('favourite-list');if(!more)list.replaceChildren();
 $('favourite-count').textContent=page.count;favouriteCursor=page.cursor;$('favourite-more').hidden=!page.has_more;
 for(const f of page.items){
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
 editingProfile=null;$('profile-form').reset();$('profile-form-title').textContent='Create taste profile';$('profile-cancel').hidden=true;
}
function editProfile(p,duplicate=false){
 editingProfile=duplicate?{key:'profile:'+crypto.randomUUID(),revision:0,metadata:p.metadata}:p;
 const f=$('profile-form').elements;
 f.name.value=p.metadata.name+(duplicate?' (copy)':'');
 f.genres.value=Array.isArray(p.metadata.genres)?p.metadata.genres.join(', '):'';
 f.artists.value=Array.isArray(p.metadata.artists)?p.metadata.artists.join(', '):'';
 f.notes.value=typeof p.metadata.notes==='string'?p.metadata.notes:'';
 $('profile-form-title').textContent=duplicate?'Duplicate taste profile':'Edit taste profile';$('profile-cancel').hidden=false;f.name.focus();
}
async function profileWrite(change){
 const r=await api('/api/v1/profiles/sync','POST',{changes:[change]});
 if(r.results[0].status==='conflict')throw new Error('Profile changed on another device. Refresh and review before retrying.');
}
async function setActive(key){
 await profileWrite({key:'active',kind:'selection',base_revision:profileSelection?.revision||0,deleted:false,metadata:{profile_key:key}});
 await loadProfiles();
}
async function loadProfiles(more=false){
 const session=token,page=await api('/api/v1/profiles?after='+(more?profileCursor:0));
 if(!session||session!==token)return;
 profileSelection=page.selection;profileCursor=page.cursor;
 const active=profileSelection?.metadata?.profile_key;
 $('profile-count').textContent=page.count;$('profile-more').hidden=!page.has_more;$('profile-clear-active').hidden=!active;
 $('active-profile').textContent=active?'An active profile is selected.':'No active profile selected.';
 const list=$('profile-list');if(!more)list.replaceChildren();
 for(const p of page.items){
  const actions=document.createElement('div');actions.className='profile-actions';
  const button=(name,fn)=>{const b=document.createElement('button');b.textContent=name;b.onclick=async()=>{b.disabled=true;try{await fn();}catch(e){report(e);}finally{b.disabled=false;}};actions.append(b);};
  button('Edit',()=>editProfile(p));button('Duplicate',()=>editProfile(p,true));
  if(p.key!==active)button('Set active',()=>setActive(p.key));
  button('Remove',async()=>{if(confirm('Remove this profile?')){await profileWrite({key:p.key,kind:'profile',base_revision:p.revision,deleted:true,metadata:{}});if(editingProfile?.key===p.key)resetProfile();await loadProfiles();}});
  const genres=Array.isArray(p.metadata.genres)?p.metadata.genres.filter(x=>typeof x==='string').join(', '):'';
  entry(list,p.metadata.name,(p.key===active?'Active · ':'')+(genres||'Taste profile'),actions);
 }
 if(!page.count)list.textContent='No taste profiles yet.';
}
$('profile-form').onsubmit=async e=>{
 e.preventDefault();const b=e.target.querySelector('button');b.disabled=true;
 try{
 const f=new FormData(e.target),name=f.get('name').trim();
 if(!name)throw new Error('Enter a profile name.');
 const split=s=>s.split(',').map(x=>x.trim()).filter(Boolean);
 const metadata={...(editingProfile?.metadata||{}),name,genres:split(f.get('genres')),artists:split(f.get('artists')),notes:f.get('notes')};
 await profileWrite({key:editingProfile?.key||'profile:'+crypto.randomUUID(),kind:'profile',base_revision:editingProfile?.revision||0,deleted:false,metadata});
 resetProfile();await loadProfiles();$('notice').textContent='Taste profile saved.';
 }catch(err){report(err);}finally{b.disabled=false;}
};
$('profile-cancel').onclick=resetProfile;
$('profile-refresh').onclick=()=>loadProfiles().catch(report);
$('profile-more').onclick=()=>loadProfiles(true).catch(report);
$('profile-clear-active').onclick=()=>setActive(null).catch(report);

async function restoreSession(){
 me=await api('/api/v1/me');token=me.device_id;
 $('auth').hidden=true;$('dashboard').hidden=false;$('logout').hidden=false;
 $('account').textContent=me.username;$('welcome').textContent='Welcome back, '+me.username+'.';
 document.querySelectorAll('.admin').forEach(el=>el.hidden=me.role!=='admin');
 $('user-metric').hidden=me.role!=='admin';view('overview');await refresh();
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
restoreSession().catch(e=>{if(e.status!==401)report(e);});
