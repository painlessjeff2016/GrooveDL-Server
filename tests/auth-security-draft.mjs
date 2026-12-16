import fs from 'node:fs';
import assert from 'node:assert/strict';
import Ajv from 'ajv/dist/2020.js';
const read=p=>JSON.parse(fs.readFileSync(p,'utf8'));
const schema=read('docs/auth-security-v2.schema.json'),f=read('tests/fixtures/auth-security-v2.json');
const ajv=new Ajv({strict:false,allErrors:true});ajv.addFormat('int64',true);ajv.addSchema(schema);
const valid=(name,v)=>ajv.getSchema(schema.$id+'#/$defs/'+name)(v);
const token='a'.repeat(64),browser='b'.repeat(64);
const all=(h,k)=>h.filter(([n])=>n.toLowerCase()===k).map(([,v])=>v);
function credential(h){
 const auth=all(h,'authorization'),cookies=all(h,'cookie').flatMap(v=>v.split(';')).map(v=>v.trim()).filter(v=>/^groovedl_session(?:\s*=|$)/.test(v));
 if(auth.length>1||cookies.length>1||auth.length&&cookies.length)return null;
 if(auth.length){const m=/^Bearer ([0-9a-f]{64})$/i.exec(auth[0]);return m&&m[1]===token?'app':null;}
 if(cookies.length!==1||cookies[0]!=='groovedl_session='+browser)return null;
 const web=all(h,'x-groovedl-web'),site=all(h,'sec-fetch-site');
 return web.length===1&&web[0]==='1'&&(site.length===0||site.length===1&&site[0]==='same-origin')?'browser':null;
}
for(const c of f.header_cases){assert.equal(credential(c.headers),c.kind,c.name);assert.equal(credential(c.headers)?200:401,c.status,c.name);}
function duplicateTop(raw){
 let i=0,depth=0,expect=false;const seen=new Set();
 while(i<raw.length){const c=raw[i++];if(c==='"'){const start=i-1;while(i<raw.length){const x=raw[i++];if(x==='\\'){i++;continue;}if(x==='"')break;}if(depth===1&&expect){const k=JSON.parse(raw.slice(start,i));if(seen.has(k))return true;seen.add(k);expect=false;}}
 else if(c==='{'||c==='['){depth++;if(depth===1&&c==='{')expect=true;}else if(c==='}'||c===']')depth--;else if(c===','&&depth===1)expect=true;
 }return false;
}
const bytes=s=>Buffer.byteLength(s,'utf8');
const nonblank=s=>!/^[\u0009-\u000d\u0020\u0085\u00a0\u1680\u2000-\u200a\u2028\u2029\u202f\u205f\u3000]*$/u.test(s);
function request(c){
 const h=c.headers||[];
 if(all(h,'authorization').length||all(h,'cookie').some(v=>v.split(';').some(x=>/^groovedl_session(?:\s*=|$)/.test(x.trim()))))return 401;
 if((c.content_type||'application/json').split(';')[0].trim().toLowerCase()!=='application/json')return 415;
 if((c.repeat||bytes(c.raw))>2097152)return 413;
 let v;try{v=JSON.parse(c.raw);if(duplicateTop(c.raw))return 422;}catch{return 422;}
 const keys=c.endpoint==='register'?['username','password','device','invitation']:['username','password','device'];
 if(!v||Array.isArray(v)||typeof v!=='object'||Object.keys(v).length!==keys.length||keys.some(k=>!Object.hasOwn(v,k)||typeof v[k]!=='string'))return 422;
 if(!valid(c.endpoint==='register'?'Register':'Login',v)||bytes(v.password)<12||bytes(v.password)>256||bytes(v.device)>128||!nonblank(v.device))return 400;
 if(c.throttled)return 429;
 if(c.endpoint==='register'&&v.invitation!=='synthetic')return 403;
 if(c.collision)return 409;
 return 200;
}
for(const c of f.requests)assert.equal(request(c),c.status,c.name);
for(const e of f.endpoints){
 const cases=f.responses.filter(c=>c.path===e.path&&c.method===e.method);assert.deepEqual(cases.map(c=>c.status).sort(),[200,...e.errors].sort());
 for(const c of cases){assert(valid(c.status===200?e.success:'Error'+c.status,c.body),e.path+' '+c.status);assert.equal(c.headers['Cache-Control'],'no-store');assert.equal(c.headers['Content-Type'],'application/json');if(c.status===429)assert.equal(c.headers['Retry-After'],'300');else assert(!Object.hasOwn(c.headers,'Retry-After'));}
}
function origin(s){
 if(typeof s!=='string'||s.trim()!==s||/[\u0000-\u0020\u007f\\?#]/.test(s))return null;
 const m=/^https:\/\/([^/]+)\/?$/i.exec(s);if(!m||m[1].includes('@')||m[1].includes('%'))return null;
 try{const u=new URL(s);if(u.username||u.password||u.hostname.endsWith('.'))return null;
 const host=m[1].startsWith('[')?m[1].slice(0,m[1].indexOf(']')+1):m[1].split(':')[0];
 if(/^\d+\.\d+\.\d+\.\d+$/.test(u.hostname)&&host!==u.hostname)return null;
 return u.origin;}catch{return null;}
}
for(const c of f.origins)assert.equal(origin(c.input),c.expected,c.input);
function delay(raw){
 const max=9223372036854775807n;
 if(typeof raw!=='string'||!/^[0-9]+$/.test(raw))return 300n;
 const n=BigInt(raw);return n>max?max:n<300n?300n:n;
}
for(const c of f.retry)assert.equal(delay(c.input).toString(),c.seconds);
console.log('Auth proposal 2: '+f.endpoints.length+' endpoint matrices, '+f.requests.length+' raw requests, '+f.header_cases.length+' credential cases, '+f.responses.length+' schema responses, '+f.origins.length+' origins, '+f.retry.length+' retry cases passed');

// Reference client transition model: no credentials in fixtures or durable logout queues.
// Storage is an abstract atomic credential/disabled-marker transaction, not an Android implementation.
class Session{
 constructor(){this.epoch=0;this.active=null;this.pending=null;this.durable=null;this.frozen=true;this.revoke=[];this.installation='installation-A';this.storageBlocked=false;}
 begin(origin,deployment){if(this.storageBlocked)throw Error('storage blocked');this.frozen=true;this.pending={epoch:++this.epoch,origin,deployment,old:this.active};return this.pending;}
 current(c){return c===this.pending&&c.epoch===this.epoch;}
 bind(c,issued,me,actualDeployment,stored=true){
  if(!this.current(c))return false;
  if(actualDeployment!==c.deployment||issued.user_id!==me.id||issued.device_id!==me.device_id){this.pending=null;return false;}
  if(!stored){this.pending=null;this.storageBlocked=true;return false;}
  const next={origin:c.origin,deployment:c.deployment,user:me.id,device:me.device_id,epoch:c.epoch};
  this.durable={active:next};this.active=next;this.pending=null;this.frozen=false;
  if(c.old&&c.old.origin===next.origin&&c.old.deployment===next.deployment&&c.old.user===next.user&&c.old.device!==next.device)this.revoke.push({using:next.device,target:c.old.device});
  return true;
 }
 logout(stored=true){const old=this.active;this.epoch++;this.frozen=true;this.pending=null;this.active=null;if(!stored){this.storageBlocked=true;return {old,complete:false};}this.durable={disabled:true};return {old,complete:true};}
 unauthorized(c,stored=true){if(c!==this.active||c.epoch!==this.epoch)return false;return this.logout(stored).complete;}
 restart(){this.active=null;this.pending=null;this.frozen=true;return this.durable?.disabled===true?'signed_out':'verification_required';}
}
const issuance=(user,device)=>({user_id:user,device_id:device}),me=(user,device)=>({id:user,device_id:device});
const s=new Session(),O='https://example.com',D='dataset-A';
let a=s.begin(O,D),b=s.begin(O,D);assert(!s.bind(a,issuance('A','1'),me('A','1'),D));assert(s.bind(b,issuance('B','2'),me('B','2'),D));
const old=s.active;a=s.begin(O,D);assert(s.bind(a,issuance('B','3'),me('B','3'),D));assert.deepEqual(s.revoke,[{using:'3',target:'2'}]);assert(!s.unauthorized(old));assert.equal(s.active.device,'3');
a=s.begin(O,D);assert(s.logout().complete);assert(!s.bind(a,issuance('B','4'),me('B','4'),D));assert.equal(s.restart(),'signed_out');
a=s.begin(O,D);assert(!s.bind(a,issuance('A','1'),me('B','1'),D));assert(s.frozen);
a=s.begin(O,D);assert(!s.bind(a,issuance('A','1'),me('A','2'),D));assert(s.frozen);
a=s.begin(O,D);assert(!s.bind(a,issuance('A','1'),me('A','1'),'dataset-B'));assert(s.frozen);
a=s.begin(O,D);assert(s.bind(a,issuance('A','1'),me('A','1'),D));a=s.begin(O,D);assert(!s.bind(a,issuance('A','2'),me('A','2'),D,false));assert(s.frozen);assert.equal(s.revoke.length,1);assert.throws(()=>s.begin(O,D),/storage blocked/);
const t=new Session();a=t.begin(O,D);assert(t.bind(a,issuance('A','1'),me('A','1'),D));assert(!t.logout(false).complete);assert(t.frozen);assert(t.storageBlocked);assert.equal(t.restart(),'verification_required');assert.equal(t.active,null);
const u=new Session();a=u.begin(O,D);assert(u.bind(a,issuance('A','1'),me('A','1'),D));a=u.begin(O,'dataset-B');assert(u.bind(a,issuance('A','2'),me('A','2'),'dataset-B'));assert.equal(u.revoke.length,0);assert.equal(u.installation,'installation-A');
console.log('Reference auth attempt, identity, storage, stale 401, logout and deployment fences passed');
