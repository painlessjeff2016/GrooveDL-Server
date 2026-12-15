import fs from 'node:fs';
import assert from 'node:assert/strict';
import Ajv2020 from 'ajv/dist/2020.js';
const read=p=>JSON.parse(fs.readFileSync(p,'utf8'));
const spec=read('docs/openapi.yaml'), fixture=read('tests/fixtures/sync-example.json');
const ajv=new Ajv2020({strict:false,allErrors:true});
const document={$id:'https://groovedl.invalid/contract',components:spec.components};
ajv.addSchema(document);
const resolve=s=>JSON.parse(JSON.stringify(s).replaceAll('"#/components/schemas/','"https://groovedl.invalid/contract#/components/schemas/'));
const schema=(p,m='post',request=true)=>request?spec.paths[p][m].requestBody.content['application/json'].schema:spec.paths[p][m].responses['200'].content['application/json'].schema;
function check(s,v,expected=true){const validate=ajv.compile(resolve(s));assert.equal(validate(v),expected,JSON.stringify(validate.errors));}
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
