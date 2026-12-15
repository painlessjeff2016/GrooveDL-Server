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

import {isDeepStrictEqual as equal} from 'node:util';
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
function candidates(intent,manifest,local){
 const order=Object.hasOwn(f.quality_mapping,intent)?f.quality_mapping[intent]:null;
 return (order??[local]).filter(x=>['LOW','HIGH','LOSSLESS','HIRES','MAX'].includes(x)&&manifest.includes(x)).slice(0,3);
}
for(const q of f.quality_cases)assert.deepEqual(candidates(q.intent,q.manifest,q.local),q.expected);
function evaluate(p,c){
 if(p.schema_version!==1)return {excluded:false,weight:0};
 const matched=[];
 const valid=(r,fields)=>Object.keys(r).every(k=>fields.includes(k))&&
  (r.action==='include'&&Number.isInteger(r.weight)&&r.weight>=1&&r.weight<=5||r.action==='exclude'&&!own(r,'weight'));
 for(const r of p.artist_rules)if(valid(r,['artist','display_name','action','weight'])&&r.artist.provider==='tido'&&r.artist.kind==='artist'&&c.credits.some(x=>id(x)===id(r.artist)))matched.push(r);
 for(const r of p.genre_rules)if(valid(r,['genre','action','weight'])&&c.genres.some(x=>genre(x)===genre(r.genre)))matched.push(r);
 return matched.some(r=>r.action==='exclude')?{excluded:true,weight:0}:{excluded:false,weight:Math.max(0,...matched.map(r=>r.weight))};
}
for(const {expected,...c} of f.rule_cases)assert.deepEqual(evaluate(f.profile,c),expected);
assert.deepEqual(evaluate({...f.profile,artist_rules:[{...f.profile.artist_rules[0],future_rule:true}]},f.rule_cases[0]),{excluded:false,weight:0});
assert(sensitive({extension:[{'access_token':'synthetic'}]}));assert(!sensitive(f.preferences));
function prefsUpdate(old,next){
 if(old.schema_version!==1||next.schema_version!==1||sensitive(next))return false;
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
