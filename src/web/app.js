'use strict';
const $=id=>document.getElementById(id);
let token='', me=null, registering=false;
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
function clearSession(){token='';me=null;$('dashboard').hidden=true;$('auth').hidden=false;$('logout').hidden=true;$('account').textContent='';$('invite-code').value='';$('invite-output').hidden=true;$('device-list').replaceChildren();$('user-list').replaceChildren();$('user-count').textContent='—';$('device-count').textContent='—';document.querySelectorAll('.admin').forEach(e=>e.hidden=true);}
function report(e){if(e.status===401){clearSession();$('auth-error').textContent=e.message;}else $('notice').textContent=e.message;}
async function refresh(){
 const devices=await api('/api/v1/devices');$('device-count').textContent=devices.filter(d=>!d.revoked_at).length;
 const list=$('device-list');list.replaceChildren();
 for(const d of devices){let b;if(!d.revoked_at&&d.id!==me.device_id){b=document.createElement('button');b.textContent='Revoke';b.onclick=async()=>{if(!confirm('Revoke this device?'))return;try{await api('/api/v1/devices/'+encodeURIComponent(d.id),'DELETE');await refresh();}catch(e){report(e);}};}entry(list,d.name,(d.id===me.device_id?'Current session · ':'')+(d.revoked_at?'Revoked':'Active')+' · '+d.created_at,b);}
 if(me.role==='admin'){const users=await api('/api/v1/users');$('user-count').textContent=users.length;$('user-list').replaceChildren();for(const u of users)entry($('user-list'),u.username,u.role+' · '+u.created_at);}
 try{const h=await api('/health');$('health').textContent='● Operational · v'+h.version+' · SQLite';$('health').className='good';}catch(e){$('health').textContent='Health check failed';$('health').className='';}
}
function view(name){if(!me||(['users','invites'].includes(name)&&me.role!=='admin'))return;for(const v of ['overview','devices','users','invites'])$(v).hidden=v!==name;document.querySelectorAll('[data-view]').forEach(b=>b.classList.toggle('active',b.dataset.view===name));$('heading').textContent=({overview:'Overview',devices:'My devices',users:'Users',invites:'Invitations'})[name];$('notice').textContent='';}
$('switch').onclick=()=>{registering=!registering;$('auth-title').textContent=registering?'Create account':'Welcome back';$('submit').textContent=registering?'Register':'Sign in';$('switch').textContent=registering?'Already registered? Sign in':'Have an invitation? Register';$('invite-field').hidden=!registering;$('login').elements.invitation.required=registering;$('login').elements.password.autocomplete=registering?'new-password':'current-password';$('auth-error').textContent='';};
$('login').onsubmit=async e=>{e.preventDefault();$('submit').disabled=true;$('auth-error').textContent='';try{const f=new FormData(e.target);const data={username:f.get('username'),password:f.get('password'),device:'Web dashboard'};if(registering)data.invitation=f.get('invitation');const session=await api('/api/v1/'+(registering?'register':'login'),'POST',data);token=session.token;me=await api('/api/v1/me');e.target.reset();$('auth').hidden=true;$('dashboard').hidden=false;$('logout').hidden=false;$('account').textContent=me.username;$('welcome').textContent='Welcome back, '+me.username+'.';document.querySelectorAll('.admin').forEach(el=>el.hidden=me.role!=='admin');$('user-metric').hidden=me.role!=='admin';view('overview');await refresh();}catch(err){if(me){report(err);}else{clearSession();$('auth-error').textContent=err.message;}}finally{$('submit').disabled=false;}};
document.querySelectorAll('[data-view]').forEach(b=>b.onclick=()=>view(b.dataset.view));
$('logout').onclick=async()=>{try{await api('/api/v1/logout','POST');clearSession();}catch(e){report(e);}};
$('create-invite').onclick=async()=>{const b=$('create-invite');b.disabled=true;try{const r=await api('/api/v1/invitations','POST');$('invite-code').value=r.invitation;$('invite-output').hidden=false;}catch(e){report(e);}finally{b.disabled=false;}};
$('copy-invite').onclick=async()=>{try{await navigator.clipboard.writeText($('invite-code').value);$('notice').textContent='Invitation copied.';}catch{ $('invite-code').select();$('notice').textContent='Copy the selected code manually.';}};
