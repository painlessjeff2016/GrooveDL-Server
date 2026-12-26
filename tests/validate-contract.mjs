import fs from 'node:fs';
import assert from 'node:assert/strict';
import Ajv2020 from 'ajv/dist/2020.js';
const read=p=>JSON.parse(fs.readFileSync(p,'utf8'));
const spec=read('docs/openapi.yaml'), fixture=read('tests/fixtures/sync-example.json');
const ajv=new Ajv2020({strict:false,allErrors:true});
// Standard OpenAPI width hint; exact bounds checked on original tokens below.
ajv.addFormat('int64',true);
const document={$id:'https://groovedl.invalid/contract',components:spec.components};
ajv.addSchema(document);
const resolve=s=>JSON.parse(JSON.stringify(s).replaceAll('"#/components/schemas/','"https://groovedl.invalid/contract#/components/schemas/'));
const schema=(p,m='post',request=true)=>request?spec.paths[p][m].requestBody.content['application/json'].schema:spec.paths[p][m].responses['200'].content['application/json'].schema;
function check(s,v,expected=true){const validate=ajv.compile(resolve(s));assert.equal(validate(v),expected,JSON.stringify(validate.errors));}
const recoveryFixture=read('tests/fixtures/recovery-cache.json');
assert.equal(new Set(recoveryFixture.cases.map(c=>c.name)).size,recoveryFixture.cases.length);
for(const status of [200,401,409,500,405]){
 const response=spec.paths[recoveryFixture.path].get.responses[String(status)];
 assert.equal(response.headers['Cache-Control'].required,true);
 check(response.headers['Cache-Control'].schema,'no-store');
 for(const bad of ['', 'public, max-age=60', 'private', 'no-cache'])check(response.headers['Cache-Control'].schema,bad,false);
 assert(recoveryFixture.cases.some(c=>c.status===status));
}
const fav='/api/v1/favourites',prof='/api/v1/profiles',lib='/api/v1/library',song='/api/v1/songs',cap='/api/v1/capabilities';
const push=(p,v,expected=true)=>check(schema(p+'/sync'),{changes:[v]},expected);
check(schema(fav+'/sync'),fixture.create);
for(const name of ['applied','retry','conflict'])check(schema(fav+'/sync','post',false),fixture[name]);
check(schema(fav+'/changes','get',false),fixture.delete_page);
check(schema(cap,'get',false),read('tests/fixtures/capabilities-response.json'));
check(schema(cap,'get',false),{},false);
const m=fixture.create.changes[0];
push(fav,{...m,metadata:{}},false);
push(song,m,false);
push(lib,{...m,kind:'playlist',metadata:{}},false);
push(lib,{...m,kind:'preferences',metadata:{}},false);
push(prof,{...m,key:'active',kind:'selection',deleted:true,metadata:{profile_key:null}},false);
const sel={key:'active',kind:'selection',metadata:{profile_key:null},deleted:false,revision:1};
check(schema(prof,'get',false),{items:[sel],count:1,cursor:1,has_more:false,selection:sel},false);
check(schema(prof,'get',false),{items:[],count:0,cursor:0,has_more:false,selection:sel});
check(schema(prof+'/changes','get',false),{changes:[sel],cursor:1,has_more:false});
function custom(resource,body){
 const limits=read('docs/capabilities.json').resources[resource];
 const bytes=v=>Buffer.byteLength(JSON.stringify(v),'utf8');
 assert(bytes(body)<=limits.request_bytes);
 assert(body.changes.length<=limits.mutations);
 assert.equal(new Set(body.changes.map(m=>m.key)).size,body.changes.length);
 for(const m of body.changes){
 assert(bytes(m.metadata)<=limits.metadata_bytes);
 if(m.deleted)continue;
 const md=m.metadata;
 const max=resource==='songs'?2048:512;
 if(typeof md.title==='string'&&(resource==='songs'||resource==='favourites'))assert(Buffer.byteLength(md.title)<=max);
 if(m.kind==='profile'||m.kind==='playlist')assert(Buffer.byteLength(md.name)<=256);
 if(m.kind==='selection'&&md.profile_key!==null)assert(Buffer.byteLength(md.profile_key)<=256);
 if(resource==='songs')assert.equal(m.key,'youtube:'+md.youtube_id);
 if(m.kind==='playlist'){
 assert.equal(new Set(md.tracks.map(t=>t.id)).size,md.tracks.length);
 for(const t of md.tracks){assert(Buffer.byteLength(t.id)<=256);assert(Buffer.byteLength(t.title)<=512);}
 }
 }
}
custom('favourites',fixture.create);
assert.throws(()=>custom('favourites',{changes:[{...m,metadata:{title:'é'.repeat(257)}}]}));
assert.throws(()=>custom('songs',{changes:[{...m,key:'youtube:AAAAAAAAAAA',metadata:{title:'Song',youtube_id:'BBBBBBBBBBB'}}]}));
assert.throws(()=>custom('library',{changes:[{...m,kind:'playlist',metadata:{name:'P',tracks:[{id:'x',title:'A'},{id:'x',title:'B'}]}}]}));
assert.throws(()=>custom('favourites',{changes:[m,m]}));
console.log('Contract fixtures, negative schemas and custom UTF-8/identity checks passed');

// Raw numeric tokens are parsed losslessly before Ajv sees rounded numbers.
// Only wire-level revision/cursor fields are subject to the i64 rule; metadata is opaque.
import {parse as losslessParse, isLosslessNumber} from 'lossless-json';
function exactInt(v){assert(isLosslessNumber(v));assert(/^(0|[1-9][0-9]*)$/.test(v.value));assert(BigInt(v.value)<=9223372036854775807n);}
function exactWire(v){
 if(Array.isArray(v)){v.forEach(exactWire);return;}
 if(!v||typeof v!=='object'||isLosslessNumber(v))return;
 for(const [k,x] of Object.entries(v)){
  if(k==='metadata')continue;
  if(k==='duration_ms'&&x===null&&v.qualification_version?.value==='2')continue;
  if(['revision','base_revision','cursor','count','at_ms','heard_ms','duration_ms'].includes(k))exactInt(x);
  else exactWire(x);
 }
}
for(const b of read('tests/fixtures/int64-boundaries.json')){
 const raw='{"base_revision":'+b.raw+'}';
 if(b.valid){const parsed=losslessParse(raw);exactWire(parsed);assert.equal(parsed.base_revision.value,b.raw);}
 else assert.throws(()=>exactWire(losslessParse(raw)));
}
const blank=/^[\u0009-\u000D\u0020\u0085\u00A0\u1680\u2000-\u200A\u2028\u2029\u202F\u205F\u3000]*$/u;
for(const [p,mutation,field] of [
 [fav,m,'title'],
 [song,{...m,key:'youtube:AAAAAAAAAAA',metadata:{title:'X',youtube_id:'AAAAAAAAAAA'}},'title'],
 [prof,{...m,kind:'profile',metadata:{name:'X'}},'name'],
 [lib,{...m,kind:'playlist',metadata:{name:'X',tracks:[]}},'name']
]){
 for(const [value,valid] of [['\u0085',false],['\uFEFF',true],[' \u2000',false]]){
  assert.equal(!blank.test(value),valid);
  push(p,{...mutation,metadata:{...mutation.metadata,[field]:value}},valid);
 }
}
for(const [title,valid] of [['\u0085',false],['\uFEFF',true]])push(lib,{...m,kind:'playlist',metadata:{name:'P',tracks:[{id:'x',title}]}},valid);
if(process.env.GROOVEDL_CONTRACT_CAPTURE){
 const captures=fs.readFileSync(process.env.GROOVEDL_CONTRACT_CAPTURE,'utf8').trim().split('\n').map(JSON.parse);
 assert(captures.length>0);
 const covered=new Set(), errorCovered=new Set(), guardCovered=new Map(), authCovered=new Set();
 const authEndpoints=read('tests/fixtures/auth-security-v2.json').endpoints;
 for(const c of captures){
  const path=c.path.split('?')[0].replace(/^\/api\/v1\/devices\/(?!inactive$|revoke-others$).+$/,'/api/v1/devices/{id}');
  if(c.recovery_capture){
   assert.equal(path,'/api/v1/dataset/recovery');
   assert.deepEqual(c.cache_control,['no-store']);
   const response=spec.paths[path][c.method==='HEAD'?'head':'get'].responses[String(c.status)];
   assert(response?.headers?.['Cache-Control']?.required);
   check(response.headers['Cache-Control'].schema,c.cache_control[0]);
   if(c.method==='HEAD'||c.status!==200){assert.equal(c.raw,'');if(c.method==='HEAD'&&c.status===200)assert.match(c.content_type,/^application\/json(?:;|$)/i);else assert.equal(c.content_type,null);}
   else{assert.match(c.content_type,/^application\/json(?:;|$)/i);check(response.content['application/json'].schema,JSON.parse(c.raw));}
   continue;
  }
  if(!spec.paths[path]?.[c.method.toLowerCase()])continue;
  const isSync=[fav,prof,lib,song,'/api/v1/media/mappings','/api/v1/history','/api/v1/taste/sanitize','/api/v1/export'].some(p=>path===p||path.startsWith(p+'/'));
  const authEndpoint=authEndpoints.find(e=>e.path===path&&e.method===c.method);
  if(c.status!==200&&!isSync&&!authEndpoint)continue;
  const response=spec.paths[path][c.method.toLowerCase()].responses[String(c.status)];
  assert(response?.content?.['application/json']?.schema,'Missing response schema: '+c.method+' '+path+' '+c.status);
  assert.match(c.content_type||'',/^application\/json(?:;|$)/i);
  if(isSync&&path!=='/api/v1/export')assert(Buffer.byteLength(c.raw,'utf8')<=read('docs/capabilities.json').response_byte_limit);
  if(c.guarded){
   for(const [name,value] of [['X-GrooveDL-Deployment',c.expected_dataset.deployment_id],['X-GrooveDL-Generation',c.expected_dataset.generation]]){assert.equal(c.headers[name],value);check(response.headers[name].schema,value);}
   assert.equal(c.headers['Cache-Control'],'no-store');
   const key=c.method+' '+path;if(!guardCovered.has(key))guardCovered.set(key,new Set());guardCovered.get(key).add(c.status);
  }
  if(c.auth_capture&&authEndpoint){assert.equal(c.headers['Cache-Control'],'no-store');check(response.headers['Cache-Control'].schema,c.headers['Cache-Control']);if(c.status===429){assert.equal(c.headers['Retry-After'],'300');check(response.headers['Retry-After'].schema,c.headers['Retry-After']);}else assert(!Object.hasOwn(c.headers,'Retry-After'));authCovered.add(c.method+' '+path+' '+c.status);const body=losslessParse(c.raw);if(path==='/api/v1/devices'&&c.status===200)for(const d of body){if(d.expires_at!==null)exactInt(d.expires_at);}if(c.status===200&&path.endsWith('/revoke-others'))exactInt(body.revoked);if(c.status===200&&path.endsWith('/inactive'))exactInt(body.removed);}
  exactWire(losslessParse(c.raw));
  check(response.content['application/json'].schema,JSON.parse(c.raw));
  if(c.status===200)covered.add(c.method+' '+path);
  else errorCovered.add(c.method+' '+path+' '+c.status);
 }
 for(const p of [fav,prof,lib,song]){
  for(const [method,suffix] of [['GET',''],['GET','/changes'],['POST','/sync']])assert(covered.has(method+' '+p+suffix),method+' '+p+suffix);
 }
 for(const key of ['GET /api/v1/capabilities','GET /api/v1/devices','DELETE /api/v1/devices/{id}','POST /api/v1/devices/revoke-others','DELETE /api/v1/devices/inactive','POST /api/v1/logout'])assert(covered.has(key),key);
 for(const p of [fav,prof,lib,song]){
  for(const [method,suffix,code] of [['GET','',401],['GET','',400],['POST','/sync',400],['POST','/sync',415],['POST','/sync',422],['POST','/sync',413]])assert(errorCovered.has(method+' '+p+suffix+' '+code),'Missing error capture: '+method+' '+p+suffix+' '+code);
 }
 assert(errorCovered.has('POST '+lib+'/sync 507'),'Missing rollback error capture');
 for(const key of ['POST /api/v1/media/mappings/set','POST /api/v1/media/mappings/lookup','GET /api/v1/media/mappings/changes'])assert(covered.has(key),key);
 for(const key of ['POST /api/v1/media/mappings/set 422','POST /api/v1/media/mappings/set 400','POST /api/v1/media/mappings/lookup 400','GET /api/v1/media/mappings/changes 401','GET /api/v1/media/mappings/changes 400'])assert(errorCovered.has(key),key);
 for(const key of ['POST /api/v1/history/append','POST /api/v1/history/delete','GET /api/v1/history/changes'])assert(covered.has(key),key);
 for(const key of ['POST /api/v1/history/append 400','GET /api/v1/history/changes 401','GET /api/v1/history/changes 400'])assert(errorCovered.has(key),key);
 for(const key of ['GET /api/v1/dataset'])assert(covered.has(key),key);
 for(const key of ['POST /api/v1/favourites/sync 409','GET /api/v1/favourites/changes 409'])assert(errorCovered.has(key),key);
 const guardPaths=Object.entries(spec.paths).filter(([p])=>/^\/api\/v1\/(favourites|profiles|library|songs|media\/mappings|history)(\/|$)/.test(p));
 for(const [p,ops] of guardPaths)for(const method of Object.keys(ops)){const key=method.toUpperCase()+' '+p;const statuses=guardCovered.get(key);assert(statuses,key);for(const code of [200,401,409])assert(statuses.has(code),key+' '+code);assert(statuses.has(400)||statuses.has(422),key+' handler error');}
 for(const [key,codes] of [['POST /api/v1/taste/sanitize',[200,400,401,404,409,413,415,422,500]],['GET /api/v1/export',[200,401,409]]]){const statuses=guardCovered.get(key);assert(statuses,key);for(const code of codes)assert(statuses.has(code),key+' '+code);}
 for(const e of authEndpoints)for(const code of [200,...e.errors.filter(x=>x!==500)])assert(authCovered.has(e.method+' '+e.path+' '+code),'Missing actual auth capture: '+e.method+' '+e.path+' '+code);
 const recovery=captures.filter(c=>c.recovery_capture);
 for(const c of read('tests/fixtures/recovery-cache.json').cases)assert(recovery.some(r=>r.name===c.name&&r.method===c.method&&r.status===c.status),'Missing actual recovery capture: '+c.name);
 console.log('Actual recovery cache/status captures: '+recovery.length);
 console.log('Auth HTTP response/header captures: '+authCovered.size+' route/status combinations');
 console.log('Production guard header validation: '+guardCovered.size+' routes');
 console.log('Actual HTTP response schemas validated: '+covered.size+' routes; '+errorCovered.size+' error route/status combinations');
}

// Regression: an otherwise valid captured list must reject overflowing count.
const countOverflow='{"items":[],"count":10000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000,"cursor":0,"has_more":false}';
assert.throws(()=>exactWire(losslessParse(countOverflow)));
exactWire(losslessParse('{"items":[],"count":9223372036854775807,"cursor":0,"has_more":false}'));
exactWire(losslessParse('{"metadata":{"count":10000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000}}'));

// Invalid error envelopes must fail the same schema used for captured errors.
const errorSchema=spec.paths[lib+'/sync'].post.responses['507'].content['application/json'].schema;
check(errorSchema,{error:{code:'response_budget_exceeded',message:'Split the batch.'}});
check(errorSchema,{error:{code:'response_budget_exceeded'}},false);
check(errorSchema,{code:'response_budget_exceeded',message:'Missing envelope'},false);

const media=read('tests/fixtures/media-identity.json'), setSchema=schema('/api/v1/media/mappings/set');
check(setSchema,{source:media.source,target:media.target,base_revision:0});
check(setSchema,{source:media.source,target:null,base_revision:0});
check(setSchema,{source:media.source,base_revision:0},false);
for(const id of media.valid_ids)check(setSchema,{source:media.source,target:{...media.target,id},base_revision:0});
for(const id of [...media.invalid_ids,'a'.repeat(241)])check(setSchema,{source:media.source,target:{...media.target,id},base_revision:0},false);

const listen=read('tests/fixtures/listening-event.json');
check(schema('/api/v1/history/append'),{events:[listen]});
check(schema('/api/v1/history/append'),{events:[{...listen,track:media.source}]},false);
check(schema('/api/v1/history/append'),{events:[{...listen,event_id:'bad'}]},false);

function qualification(e){
 if(!Number.isSafeInteger(e.heard_ms)||e.heard_ms<1||e.heard_ms>86400000)return false;
 const d=e.duration_ms;
 if(d!==null&&(!Number.isSafeInteger(d)||d<1||d>86400000))return false;
 if(e.qualification_version===1)return e.provenance===undefined&&d!==null&&e.heard_ms>=Math.min(30000,Math.ceil(d/2));
 if(e.qualification_version!==2)return false;
 if(e.provenance==='legacy_qualified')return d===null&&e.heard_ms>=1000;
 return e.provenance==='measured'&&e.heard_ms>=(d===null?30000:Math.min(30000,Math.max(1000,Math.floor(d/2))));
}
for(const c of read('tests/fixtures/listening-qualification.json')){
 const e={...listen,duration_ms:c.duration_ms,heard_ms:c.heard_ms,provenance:c.provenance};
 const validate=ajv.compile(resolve(schema('/api/v1/history/append')));
 assert.equal(validate({events:[e]})&&qualification(e),c.valid,c.name);
 if(c.valid)exactWire(losslessParse(JSON.stringify(e)));
}
const noDuration={...listen};delete noDuration.duration_ms;
check(schema('/api/v1/history/append'),{events:[noDuration]},false);
assert.throws(()=>exactWire(losslessParse('{"qualification_version":1,"duration_ms":null}')));
assert.throws(()=>exactWire(losslessParse('{"qualification_version":2,"heard_ms":null}')));

// Optional in v1 means absent only, never explicit null.
const v1listen={...listen,qualification_version:1};delete v1listen.provenance;
check(schema('/api/v1/history/append'),{events:[v1listen]});
for(const e of [v1listen,listen])check(schema('/api/v1/history/append'),{events:[{...e,provenance:null}]},false);
check(schema('/api/v1/history/append'),{events:[{...v1listen,provenance:'measured'}]},false);
const noProvenance={...listen};delete noProvenance.provenance;
check(schema('/api/v1/history/append'),{events:[noProvenance]},false);
