'use strict';
const $=id=>document.getElementById(id);
let token='', me=null, registering=false, favouriteCursor=0;
async function api(path,method='GET',data){
 const headers={};if(token)headers.Authorization='Bearer '+token;
 if(data!==undefined)headers['Content-Type']='application/json';
 const r=await fetch(path,{method,headers,body:data===undefined?undefined:JSON.stringify(data),cache:'no-store'});
 if(!r.ok){const e=new Error(({400:'Invalid input',401:'Invalid credentials or expired session',403:'Access denied or invalid invitation',404:'Not found',409:'Account already exists',429:'Too many requests'})[r.status]||'Request failed ('+r.status+')');e.status=r.status;throw e;}
 return r.json();
}
function entry(parent,title,detail,action){
 const row=document.createElement('div');row.className='entry';const text=document.createElement('div');const strong=document.createElement('strong');strong.textContent=title;const small=document.createElement('small');small.textContent=detail;text.append(strong,small);row.append(text);if(action)row.append(action);parent.append(row);
}
function clearSession(){$('favourite-list').replaceChildren();$('favourite-count').textContent='—';$('favourite-form').reset();updateFavouriteFields();$('favourite-more').hidden=true;favouriteCursor=0;token='';me=null;$('dashboard').hidden=true;$('auth').hidden=false;$('logout').hidden=true;$('account').textContent='';$('invite-code').value='';$('invite-output').hidden=true;$('device-list').replaceChildren();$('user-list').replaceChildren();$('user-count').textContent='—';$('device-count').textContent='—';document.querySelectorAll('.admin').forEach(e=>e.hidden=true);}
function report(e){if(e.status===401){clearSession();$('auth-error').textContent=e.message;}else $('notice').textContent=e.message;}
async function refresh(){
 await loadFavourites();
 const devices=await api('/api/v1/devices');$('device-count').textContent=devices.filter(d=>!d.revoked_at).length;
 const list=$('device-list');list.replaceChildren();
 for(const d of devices){let b;if(!d.revoked_at&&d.id!==me.device_id){b=document.createElement('button');b.textContent='Revoke';b.onclick=async()=>{if(!confirm('Revoke this device?'))return;try{await api('/api/v1/devices/'+encodeURIComponent(d.id),'DELETE');await refresh();}catch(e){report(e);}};}entry(list,d.name,(d.id===me.device_id?'Current session · ':'')+(d.revoked_at?'Revoked':'Active')+' · '+d.created_at,b);}
 if(me.role==='admin'){const users=await api('/api/v1/users');$('user-count').textContent=users.length;$('user-list').replaceChildren();for(const u of users)entry($('user-list'),u.username,u.role+' · '+u.created_at);}
 try{const h=await api('/health');$('health').textContent='● Operational · v'+h.version+' · SQLite';$('health').className='good';}catch(e){$('health').textContent='Health check failed';$('health').className='';}
}
function view(name){if(!me||(['users','invites'].includes(name)&&me.role!=='admin'))return;for(const v of ['overview','devices','users','invites','favourites'])$(v).hidden=v!==name;document.querySelectorAll('[data-view]').forEach(b=>b.classList.toggle('active',b.dataset.view===name));$('heading').textContent=({overview:'Overview',devices:'My devices',users:'Users',invites:'Invitations',favourites:'Favourites'})[name];$('notice').textContent='';if(name==='favourites')loadFavourites().catch(report);}
$('switch').onclick=()=>{registering=!registering;$('auth-title').textContent=registering?'Create account':'Welcome back';$('submit').textContent=registering?'Register':'Sign in';$('switch').textContent=registering?'Already registered? Sign in':'Have an invitation? Register';$('invite-field').hidden=!registering;$('login').elements.invitation.required=registering;$('login').elements.password.autocomplete=registering?'new-password':'current-password';$('auth-error').textContent='';};
$('login').onsubmit=async e=>{e.preventDefault();$('submit').disabled=true;$('auth-error').textContent='';try{const f=new FormData(e.target);const data={username:f.get('username'),password:f.get('password'),device:'Web dashboard'};if(registering)data.invitation=f.get('invitation');const session=await api('/api/v1/'+(registering?'register':'login'),'POST',data);token=session.token;me=await api('/api/v1/me');e.target.reset();$('auth').hidden=true;$('dashboard').hidden=false;$('logout').hidden=false;$('account').textContent=me.username;$('welcome').textContent='Welcome back, '+me.username+'.';document.querySelectorAll('.admin').forEach(el=>el.hidden=me.role!=='admin');$('user-metric').hidden=me.role!=='admin';view('overview');await refresh();}catch(err){if(me){report(err);}else{clearSession();$('auth-error').textContent=err.message;}}finally{$('submit').disabled=false;}};
document.querySelectorAll('[data-view]').forEach(b=>b.onclick=()=>view(b.dataset.view));
$('logout').onclick=async()=>{try{await api('/api/v1/logout','POST');clearSession();}catch(e){report(e);}};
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
