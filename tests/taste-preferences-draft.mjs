import fs from 'node:fs';
import assert from 'node:assert/strict';
import Ajv2020 from 'ajv/dist/2020.js';
const read=p=>JSON.parse(fs.readFileSync(p,'utf8'));
const s=read('docs/taste-preferences-v1.schema.json'), f=read('tests/fixtures/taste-preferences-v1.json');
const ajv=new Ajv2020({strict:false,allErrors:true});ajv.addSchema(s);
const profile=ajv.compile({$ref:s.$id+'#/$defs/Profile'}), prefs=ajv.compile({$ref:s.$id+'#/$defs/Preferences'});
assert(profile(f.profile),JSON.stringify(profile.errors));assert(prefs(f.preferences),JSON.stringify(prefs.errors));
assert(!profile(f.legacy_profile));assert(!prefs(f.legacy_preferences));
const p=structuredClone(f.profile);p.artist_rules[0].artist.provider='youtube';assert(!profile(p));
p.artist_rules[0].artist.provider='tido';p.artist_rules[0].weight=0;assert(!profile(p));
p.artist_rules[0].weight=3;p.artist_rules[0].action='exclude';assert(!profile(p));delete p.artist_rules[0].weight;assert(profile(p));
assert(!prefs({...f.preferences,quality_intent:'MAX'}));assert(!prefs({...f.preferences,schema_version:2}));
console.log('Proposed taste/preferences v1 authoring schema fixtures passed');

// JSON structural equality for finite safe-number fixtures; missing sentinel distinct.
function equal(a,b){
 if(a===b)return true;
 if(a===null||b===null||typeof a!=='object'||typeof b!=='object')return false;
 if(Array.isArray(a)!==Array.isArray(b))return false;
 if(Array.isArray(a))return a.length===b.length&&a.every((v,i)=>equal(v,b[i]));
 const keys=Object.keys(a);return keys.length===Object.keys(b).length&&keys.every(k=>Object.hasOwn(b,k)&&equal(a[k],b[k]));
}
const own=(o,k)=>Object.hasOwn(o,k);
const missing=Symbol('missing'), value=(o,k)=>own(o,k)?o[k]:missing;
function merge(base,local,remote){
 if(remote===null)return {blocked:'remote_deleted'};
 if([base,local,remote].some(x=>x.schema_version!==1))return {blocked:'unsupported_version'};
 const result=structuredClone(remote), conflicts=[];
 for(const k of new Set([...Object.keys(base),...Object.keys(local)])){
  const b=value(base,k),l=value(local,k),r=value(remote,k);
  if(equal(b,l))continue;
  if(!equal(r,b)&&!equal(r,l)){conflicts.push(k);continue;}
  if(l===missing)delete result[k];else Object.defineProperty(result,k,{value:structuredClone(l),enumerable:true,writable:true,configurable:true});
 }
 return conflicts.length?{conflicts}:{expected:result};
}
for(const {base,local,remote,...expected} of f.merge_cases)assert.deepEqual(merge(base,local,remote),expected);
const first=f.merge_cases[0], newer={...first.remote,quality_intent:'hires_preferred'};
assert.deepEqual(merge(first.base,first.local,newer),{conflicts:['quality_intent']});
const ws=/^[\u0009-\u000D\u0020\u0085\u00A0\u1680\u2000-\u200A\u2028\u2029\u202F\u205F\u3000]+|[\u0009-\u000D\u0020\u0085\u00A0\u1680\u2000-\u200A\u2028\u2029\u202F\u205F\u3000]+$/g;
const genre=s=>s.replace(ws,'').replace(/[A-Z]/g,c=>c.toLowerCase());
const id=r=>JSON.stringify([r.provider,r.kind,r.id]);
const identity=r=>r!==null&&typeof r==='object'&&!Array.isArray(r)&&r.provider==='tido'&&r.kind==='artist'&&typeof r.id==='string'&&r.id.length>=1&&r.id.length<=240&&!/[^A-Za-z0-9._:-]/.test(r.id);
const ref=r=>identity(r)&&Object.keys(r).length===3;
const artistRule=ajv.compile({$ref:s.$id+'#/$defs/Profile/properties/artist_rules/items'});
const genreRule=ajv.compile({$ref:s.$id+'#/$defs/Profile/properties/genre_rules/items'});
const supportedRule=(k,r)=>k==='artist_rules'?artistRule(r)&&ref(r.artist)&&bytes(r.display_name)<=512:genreRule(r)&&bytes(r.genre)<=128;
const bytes=s=>Buffer.byteLength(s,'utf8');
const reserved=new Set(f.reserved_keys);
function sensitive(x){return x!==null&&typeof x==='object'&&Object.entries(x).some(([k,v])=>reserved.has(k.replace(/[^A-Za-z0-9]/g,'').toLowerCase())||sensitive(v));}
function semantic(p){
 return profile(p)&&!sensitive(p)&&bytes(JSON.stringify(p))<=32768&&bytes(p.name)<=256&&bytes(p.notes??'')<=4000&&
 p.artist_rules.every(r=>bytes(r.display_name)<=512)&&p.genre_rules.every(r=>bytes(r.genre)<=128)&&
 (p.legacy_artist_labels??[]).every(s=>bytes(s)<=512)&&(p.legacy_genre_labels??[]).every(s=>bytes(s)<=128)&&
 new Set(p.artist_rules.map(r=>id(r.artist))).size===p.artist_rules.length&&new Set(p.genre_rules.map(r=>genre(r.genre))).size===p.genre_rules.length;
}
assert(semantic(f.profile));assert(!semantic({...f.profile,name:'é'.repeat(129)}));
assert(semantic({...f.profile,name:'é'.repeat(128)}));
assert(!semantic({...f.profile,artist_rules:[f.profile.artist_rules[0],{...f.profile.artist_rules[0],display_name:'Different'}]}));
assert(!semantic({...f.profile,genre_rules:[...f.profile.genre_rules,{genre:' GRUNGE ',action:'exclude'}]}));
for(const field of ['name','display_name','genre','legacy_artist_labels','legacy_genre_labels']){
 for(const [v,valid] of [['\u205f',false],['\u0085',false],['\ufeff',true]]){
  const p=structuredClone(f.profile);
  if(field==='display_name')p.artist_rules[0].display_name=v;else if(field==='genre')p.genre_rules[0].genre=v;else if(field.startsWith('legacy'))p[field]=[v];else p[field]=v;
  assert.equal(profile(p),valid,field);
 }
}
function candidates(intent,manifest,local,supported){
 const order=Object.hasOwn(f.quality_mapping,intent)?f.quality_mapping[intent]:null;
 return (order??[local]).filter(x=>['LOW','HIGH','LOSSLESS','HIRES','MAX'].includes(x)&&manifest.includes(x)&&supported.includes(x)).slice(0,3);
}
for(const q of f.quality_cases)assert.deepEqual(candidates(q.intent,q.manifest,q.local,q.supported),q.expected);
function evaluate(p,c){
 if(p.schema_version!==1)return {excluded:false,weight:0};
 const matched=[];
 for(const r of (Array.isArray(p.artist_rules)?p.artist_rules:[]))if(supportedRule('artist_rules',r)&&c.credits.some(x=>identity(x)&&id(x)===id(r.artist)))matched.push(r);
 for(const r of (Array.isArray(p.genre_rules)?p.genre_rules:[]))if(supportedRule('genre_rules',r)&&c.genres.some(x=>typeof x==='string'&&genre(x)===genre(r.genre)))matched.push(r);
 return matched.some(r=>r.action==='exclude')?{excluded:true,weight:0}:{excluded:false,weight:Math.max(0,...matched.map(r=>r.weight))};
}
for(const {expected,...c} of f.rule_cases)assert.deepEqual(evaluate(f.profile,c),expected);
assert.deepEqual(evaluate({...f.profile,artist_rules:[{...f.profile.artist_rules[0],future_rule:true}]},f.rule_cases[0]),{excluded:false,weight:0});
assert(sensitive({extension:[{'access_token':'synthetic'}]}));assert(!sensitive(f.preferences));
function prefsUpdate(old,next){
 if(old.schema_version!==1||next.schema_version!==1||sensitive(old)||sensitive(next))return false;
 for(const k of new Set([...Object.keys(old),...Object.keys(next)])){
  if(equal(value(old,k),value(next,k)))continue;
  if(!['provider_preference','quality_intent'].includes(k))return false;
  if(own(next,k)&&!prefs({schema_version:1,[k]:next[k]}))return false;
 }
 return true;
}
const future={schema_version:1,quality_intent:'future_quality',extension:{nested:[null,1]}};
assert(prefsUpdate(future,{...future,provider_preference:'tido'}));
assert(!prefsUpdate(future,{...future,quality_intent:'MAX'}));
assert(!prefsUpdate(future,{...future,extension:{nested:[]}}));
assert(!prefsUpdate(future,{...future,provider_preference:'tido',password:'synthetic'}));
assert(!prefsUpdate(future,{...future,schema_version:2}));
const converted={...f.legacy_profile,schema_version:1,artist_rules:[],genre_rules:[],legacy_artist_labels:f.legacy_profile.artists,legacy_genre_labels:f.legacy_profile.genres};
assert(semantic(converted));assert.deepEqual(converted.artists,f.legacy_profile.artists);
assert(!prefs({...f.preferences,provider_preference:'eclipsemusic'}));
console.log('Proposal 2 reference merge, semantic, privacy, quality and identity checks passed');

 // Quarantine remediation is a separate explicit CAS operation, not a generic patch.
const reservedName=k=>reserved.has(k.replace(/[^A-Za-z0-9]/g,'').toLowerCase());
function cleaned(x){
 if(Array.isArray(x))return x.map(cleaned);
 if(x!==null&&typeof x==='object')return Object.fromEntries(Object.entries(x).filter(([k])=>!reservedName(k)).map(([k,v])=>[k,cleaned(v)]));
 return x;
}
function sanitize(record,request){
 if(request.confirmed!==true||record.deleted||!sensitive(record.metadata))return {status:'rejected'};
 if(request.base_revision!==record.revision)return {status:'conflict'};
 // Server derives replacement from current record; no caller-supplied metadata accepted.
 if(Object.keys(request).some(k=>!['confirmed','base_revision'].includes(k)))return {status:'rejected'};
 const metadata=cleaned(record.metadata);
 return {status:'applied',metadata};
}
const quarantined={revision:7,deleted:false,metadata:{schema_version:1,quality_intent:'standard',accountToken:'synthetic',extension:{safe:[1,{ 'ACCOUNT_Token':'synthetic',keep:null}], 'Account-Token':'synthetic'}}};
const safe={schema_version:1,quality_intent:'standard',extension:{safe:[1,{keep:null}]}};
assert(sensitive(quarantined.metadata));assert(!sensitive(safe));
for(const key of ['accountToken','ACCOUNT_TOKEN','account-token'])assert(sensitive({nested:[{[key]:'synthetic'}]}));
assert(!semantic({...f.profile,accountToken:'synthetic'}));
assert(!prefsUpdate(quarantined.metadata,safe));
assert.deepEqual(sanitize(quarantined,{confirmed:true,base_revision:7}),{status:'applied',metadata:safe});
assert.deepEqual(sanitize(quarantined,{confirmed:true,base_revision:6}),{status:'conflict'});
assert.deepEqual(sanitize(quarantined,{confirmed:false,base_revision:7}),{status:'rejected'});
assert.deepEqual(sanitize(quarantined,{confirmed:true,base_revision:7,metadata:{}}),{status:'rejected'});
assert(sensitive(quarantined.metadata)); // original journal snapshot is not rewritten
assert(prefsUpdate(safe,{...safe,provider_preference:'tido'}));
 // Profile updates preserve opaque rules in their original relative order, including multiplicity.
function arrayUpdate(k,old,next){
 if(!Array.isArray(old)||!Array.isArray(next)||next.length>100)return false;
 const opaque=a=>a.filter(r=>!supportedRule(k,r));
 if(!equal(opaque(old),opaque(next)))return false;
 // Reserve any recognizable identity, even when its rule is opaque.
 const keys=next.map(r=>k==='artist_rules'&&identity(r?.artist)?id(r.artist):k==='genre_rules'&&typeof r?.genre==='string'&&genre(r.genre)?genre(r.genre):null).filter(x=>x!==null);
 return new Set(keys).size===keys.length;
}
function profileUpdate(old,next){
 if(old.schema_version!==1||next.schema_version!==1||sensitive(old)||sensitive(next)||bytes(JSON.stringify(next))>32768)return false;
 for(const k of ['name','artist_rules','genre_rules'])if(!own(next,k))return false;
 for(const k of new Set([...Object.keys(old),...Object.keys(next)])){
  if(equal(value(old,k),value(next,k)))continue;
  if(k==='artist_rules'||k==='genre_rules'){if(!arrayUpdate(k,old[k],next[k]))return false;continue;}
  if(!['name','notes','legacy_artist_labels','legacy_genre_labels'].includes(k))return false;
  if(!own(next,k)){if(k==='name')return false;continue;}
  const probe={...f.profile,[k]:next[k]};
  if(!semantic(probe))return false;
 }
 return true;
}
const opaque={artist:{provider:'tido',kind:'artist',id:'future:1'},display_name:'Future',action:'include',weight:3,future_rule:true};
const opaque2={...opaque,artist:{...opaque.artist,id:'future:2'}};
const original={...f.profile,artist_rules:[f.profile.artist_rules[0],opaque,opaque2],notes:{unsupported:true}};
const changed={...original,artist_rules:[opaque,{...f.profile.artist_rules[0],weight:5},opaque2]};
assert(!semantic(original));assert(profileUpdate(original,changed));
assert(profileUpdate(original,{...original,name:'Renamed'}));
assert(!profileUpdate(original,{...original,artist_rules:[...original.artist_rules,{...opaque,artist:{...opaque.artist,id:'future:3'}}]}));
assert(!profileUpdate(original,{...original,artist_rules:[f.profile.artist_rules[0],{...opaque,weight:4},opaque2]}));
assert(!profileUpdate(original,{...original,artist_rules:[f.profile.artist_rules[0],opaque2]}));
assert(!profileUpdate(original,{...original,artist_rules:[f.profile.artist_rules[0],opaque2,opaque]}));
assert(!profileUpdate(original,{...original,artist_rules:[...original.artist_rules,{artist:opaque.artist,display_name:'Duplicate',action:'include',weight:1}]}));
const noName={...original};delete noName.name;assert(!profileUpdate(original,noName));
assert(!profileUpdate(original,{...original,notes:42}));assert(profileUpdate(original,{...original,notes:'Replaced explicitly'}));
assert(!profileUpdate(original,{...original,schema_version:2}));
assert(!profileUpdate(f.legacy_profile,converted)); // conversion separate from ordinary edit
for(const bad of ['not a canonical id','artist:1\n','',undefined]){
 const r={...f.profile.artist_rules[0],artist:{provider:'tido',kind:'artist',id:bad}};
 assert.deepEqual(evaluate({...f.profile,artist_rules:[r]},{credits:[r.artist],genres:[]}),{excluded:false,weight:0});
}
assert.deepEqual(evaluate({...f.profile,artist_rules:[null]},{credits:[],genres:[]}),{excluded:false,weight:0});
function retry(order,results){
 const attempts=[];
 for(const request of [...new Set(order)].slice(0,3)){
  const result=results[attempts.length]??'unknown';attempts.push(request);
  if(!['format_unavailable','unsupported_format'].includes(result))return {attempts,terminal:result};
 }
 return {attempts,terminal:'exhausted'};
}
for(const {results,...expected} of f.retry_cases)assert.deepEqual(retry(candidates('hires_preferred',['HIRES','LOSSLESS','HIGH'], 'LOSSLESS',['HIRES','LOSSLESS','HIGH']),results),expected);
assert.deepEqual(retry(['HIRES','HIRES','LOSSLESS','HIGH','LOW'],['format_unavailable','format_unavailable','format_unavailable','ok']),{attempts:['HIRES','LOSSLESS','HIGH'],terminal:'exhausted'});
assert.deepEqual(merge({schema_version:1,extension:{n:0}},{schema_version:1,extension:{n:-0}},{schema_version:1,extension:{n:1}}),{expected:{schema_version:1,extension:{n:1}}});
assert(prefsUpdate({schema_version:1,extension:{n:0}},{schema_version:1,extension:{n:-0},provider_preference:'tido'}));
console.log('Proposal 3 quarantine, opaque rules, retry traces and signed-zero checks passed');

for(const bad of [null,{},42,'not an array',false,undefined]){
 assert.deepEqual(evaluate({...f.profile,artist_rules:bad},{credits:[],genres:['grunge']}),{excluded:false,weight:3});
 assert.deepEqual(evaluate({...f.profile,genre_rules:bad},f.rule_cases[0]),{excluded:false,weight:4});
}
for(const bad of [false,'false','true',1,0,[],{},null,undefined])assert.deepEqual(sanitize(quarantined,{confirmed:bad,base_revision:7}),{status:'rejected'});
import {parse as losslessParse,isLosslessNumber} from 'lossless-json';
ajv.addFormat('int64',true);
const wireRaw=fs.readFileSync('docs/taste-quarantine-v1.schema.json','utf8');
const wireExact=losslessParse(wireRaw);
const exactBounds=[];
function collectBounds(v){
 if(!v||typeof v!=='object'||isLosslessNumber(v))return;
 if(v['x-int64']===true)exactBounds.push(v.maximum.value);
 for(const x of Object.values(v))collectBounds(x);
}
collectBounds(wireExact);
assert.deepEqual(exactBounds,Array(4).fill('9223372036854775807'));
const w=JSON.parse(wireRaw);ajv.addSchema(w);
const check=n=>ajv.compile({$ref:w.$id+'#/$defs/'+n});
const request=check('SanitizeRequest'),success=check('SanitizeSuccess'),marker=check('QuarantinedRecord');
const req={resource:'library',key:'settings',base_revision:7,confirmed:true};
assert(request(req));assert(request({...req,resource:'profiles',key:'profile:one'}));
for(const bad of [false,'false','true',1,[],{},null,undefined])assert(!request({...req,confirmed:bad}));
assert(!request({...req,resource:'profiles',key:'active'}));assert(!request({...req,key:'playlist:one'}));assert(!request({...req,base_revision:0}));assert(!request({...req,metadata:{}}));
function project(record){
 if(!sensitive(record.metadata))return structuredClone(record);
 return {key:record.key,kind:record.kind,revision:record.revision,deleted:false,metadata:null,quarantined:true};
}
const oldRecord={...quarantined,key:'settings',kind:'preferences'};
const projected=project(oldRecord);
assert(marker(projected));assert(!JSON.stringify(projected).includes('synthetic'));
assert(!marker({...projected,metadata:{accountToken:'synthetic'}}));
assert.deepEqual(project({...oldRecord,metadata:safe}),{...oldRecord,metadata:safe});
// Flat request object: detect all duplicate decoded top-level keys before lossless parse.
 // The JSON parser validates complete syntax; this scanner only identifies member names.
function uniqueTopLevel(raw){
 let depth=0,expectKey=false;const seen=new Set();
 for(let i=0;i<raw.length;i++){
  const ch=raw[i];
  if(ch==='"'){
   const start=i;for(i++;i<raw.length;i++){if(raw[i]==='\\'){i++;continue;}if(raw[i]==='"')break;}
   if(depth===1&&expectKey){const k=JSON.parse(raw.slice(start,i+1));if(seen.has(k))return false;seen.add(k);expectKey=false;}
  }else if(ch==='{'||ch==='['){depth++;if(depth===1&&ch==='{')expectKey=true;}
  else if(ch==='}'||ch===']')depth--;
  else if(ch===','&&depth===1)expectKey=true;
 }
 return true;
}
function exactPositive(v){return isLosslessNumber(v)&&/^[1-9][0-9]*$/.test(v.value)&&BigInt(v.value)<=9223372036854775807n;}
function rawRequestStatus(raw){
 try{
  const p=losslessParse(raw);
  if(!uniqueTopLevel(raw)||!p||typeof p!=='object'||Array.isArray(p)||isLosslessNumber(p))return 422;
  if(Object.keys(p).length!==4||!['resource','key','base_revision','confirmed'].every(k=>own(p,k)))return 422;
  if(typeof p.resource!=='string'||typeof p.key!=='string'||p.confirmed!==true||!exactPositive(p.base_revision))return 422;
  if(!['profiles','library'].includes(p.resource)||p.key.length<1||p.key.length>256||/[^A-Za-z0-9:._-]/.test(p.key)||(p.resource==='profiles'?p.key==='active':p.key!=='settings'))return 400;
  return 200;
 }catch{return 422;}
}
for(const c of read('tests/fixtures/taste-sanitize-wire-cases.json'))assert.equal(rawRequestStatus(c.raw),c.status,c.name);
for(const raw of ['9223372036854775807','9223372036854775808','9223372036854776000','1.0','1e0','"7"','true','0']){
 for(const field of ['revision','base_revision']){
  const v=losslessParse('{"'+field+'":'+raw+'}')[field];
  assert.equal(exactPositive(v),raw==='9223372036854775807');
 }
}
const wireError=(http,code,message)=>({http,body:{error:{code,message}}});
function sanitizeWire(record,req){
 const status=rawRequestStatus(JSON.stringify(req));
 if(status===422)return wireError(422,'invalid_json','Invalid JSON fields.');
 if(status===400)return wireError(400,'invalid_request','Invalid request.');
 if(!record||record.deleted||record.key!==req.key||record.kind!==(req.resource==='profiles'?'profile':'preferences'))return {http:404,body:{error:{code:'not_found',message:'Resource not found.'}}};
 if(record.revision!==req.base_revision||!sensitive(record.metadata))return {http:409,body:{error:{code:'conflict',message:'Request conflicts with current state.'}}};
 const result=sanitize(record,{confirmed:req.confirmed,base_revision:req.base_revision});
 assert.equal(result.status,'applied');
 return {http:200,body:{status:'applied',revision:record.revision+1}};
}
const ok=sanitizeWire(oldRecord,req);assert(success(ok.body));assert.equal(ok.http,200);
assert.deepEqual(ok.body,{status:'applied',revision:8});
assert(!success({...ok.body,metadata:safe}));
const conflict=sanitizeWire(oldRecord,{...req,base_revision:6});assert.equal(conflict.http,409);assert(check('SanitizeConflict')(conflict.body));
assert(!JSON.stringify(conflict).includes('synthetic'));
assert.equal(sanitizeWire(null,req).http,404);
assert.equal(sanitizeWire({...oldRecord,metadata:safe},req).http,409);
 // All metadata surfaces use the same projection; journal cursor is independent of projection.
const journal=[oldRecord,{...oldRecord,revision:8,metadata:safe}];
const page={changes:journal.map(project),cursor:8,has_more:false};
assert(marker(page.changes[0]));assert.equal(page.changes[1].revision,8);assert(!JSON.stringify(page).includes('synthetic'));
const exported={format_version:2,library:[project(oldRecord)]};
assert(marker(exported.library[0]));assert(!JSON.stringify(exported).includes('synthetic'));
assert(sensitive(oldRecord.metadata));
console.log('Proposal 4 malformed containers, strict confirmation and quarantine wire/projection checks passed');

for(const c of read('tests/fixtures/taste-sanitize-wire-cases.json')){
 if(c.status===200)continue;
 // Raw lexical and duplicate-member cases must be checked before object conversion.
 const status=rawRequestStatus(c.raw);
 assert.equal(status,c.status,c.name);
}
for(const bad of [{...req,confirmed:'false'},{...req,confirmed:undefined},{...req,base_revision:'7'},{...req,metadata:{}}]){
 assert.deepEqual(sanitizeWire(oldRecord,bad),wireError(422,'invalid_json','Invalid JSON fields.'));
}
for(const bad of [{...req,resource:'songs'},{...req,key:'playlist:one'},{...req,resource:'profiles',key:'active'}]){
 assert.deepEqual(sanitizeWire(oldRecord,bad),wireError(400,'invalid_request','Invalid request.'));
}
assert.equal(sanitizeWire({...oldRecord,deleted:true},req).http,404);
assert.equal(sanitizeWire({...oldRecord,kind:'playlist'},req).http,404);
console.log('Proposal 4.1 exact wire bounds and rejection matrix passed');
