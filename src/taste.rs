//! 0.8.8 contract 4.1: metadata validation and quarantine primitives.
//! Kept separate from route wiring until all read/write/export surfaces can switch together.
use serde_json::{Value,Map,json};
use std::collections::HashSet;
use std::sync::OnceLock;

fn reserved()->&'static HashSet<String>{
 static KEYS:OnceLock<HashSet<String>>=OnceLock::new();
 KEYS.get_or_init(||{
  let keys:Vec<String>=serde_json::from_str(include_str!("../docs/portable-reserved-keys.json")).expect("reserved keys");
  keys.into_iter().collect()
 })
}
fn reserved_name(s:&str)->bool{
 let canonical:String=s.bytes().filter(u8::is_ascii_alphanumeric).map(|b|b.to_ascii_lowercase() as char).collect();
 reserved().contains(&canonical)
}
pub fn sensitive(v:&Value)->bool{
 match v{Value::Object(o)=>o.iter().any(|(k,x)|reserved_name(k)||sensitive(x)),Value::Array(a)=>a.iter().any(sensitive),_=>false}
}
pub fn cleaned(v:&Value)->Value{
 match v{Value::Object(o)=>Value::Object(o.iter().filter(|(k,_)|!reserved_name(k)).map(|(k,x)|(k.clone(),cleaned(x))).collect()),Value::Array(a)=>Value::Array(a.iter().map(cleaned).collect()),_=>v.clone()}
}
pub fn project(key:String,kind:String,revision:i64,deleted:bool,metadata:Value)->Value{
 if deleted{return json!({"key":key,"kind":kind,"revision":revision,"deleted":true,"metadata":{}})}
 if sensitive(&metadata){json!({"key":key,"kind":kind,"revision":revision,"deleted":false,"metadata":null,"quarantined":true})}
 else{json!({"key":key,"kind":kind,"revision":revision,"deleted":false,"metadata":metadata})}
}

// Exact decimal exponent arithmetic, without floating point or exponent expansion.
// Canonical exponent is sign + decimal magnitude; adding a mantissa-length offset
// costs O(number of exponent digits), including exponents outside i64.
fn magnitude(s:&str)->&str{let t=s.trim_start_matches('0');if t.is_empty(){"0"}else{t}}
fn add_mag(a:&str,b:&str)->String{
 let mut a=a.bytes().rev();let mut b=b.bytes().rev();let mut carry=0;let mut out=Vec::new();
 loop{let x=a.next();let y=b.next();if x.is_none()&&y.is_none()&&carry==0{break}
 let sum=x.map(|v|v-b'0').unwrap_or(0)+y.map(|v|v-b'0').unwrap_or(0)+carry;out.push(b'0'+sum%10);carry=sum/10;}
 out.reverse();String::from_utf8(out).expect("decimal")
}
fn sub_mag(a:&str,b:&str)->String{
 let mut b=b.bytes().rev();let mut borrow=0i16;let mut out=Vec::new();
 for x in a.bytes().rev(){let mut d=(x-b'0') as i16-b.next().map(|v|(v-b'0') as i16).unwrap_or(0)-borrow;borrow=0;if d<0{d+=10;borrow=1}out.push(b'0'+d as u8);}
 while out.len()>1&&out.last()==Some(&b'0'){out.pop();}out.reverse();String::from_utf8(out).expect("decimal")
}
fn signed_sum(neg:bool,a:&str,offset:i128)->String{
 let a=magnitude(a);let b=offset.unsigned_abs().to_string();let bn=offset<0;
 let (sign,m)=if neg==bn{(neg,add_mag(a,&b))}else{
 match a.len().cmp(&b.len()).then_with(||a.cmp(&b)){
 std::cmp::Ordering::Greater=>(neg,sub_mag(a,&b)),std::cmp::Ordering::Less=>(bn,sub_mag(&b,a)),std::cmp::Ordering::Equal=>(false,"0".into())}
 };
 if sign&&m!="0"{format!("-{m}")}else{m}
}
fn decimal(s:&str)->(bool,String,String){
 let (negative,s)=s.strip_prefix('-').map_or((false,s),|x|(true,x));
 let (mantissa,exponent)=s.split_once(['e','E']).unwrap_or((s,"0"));
 let (eneg,exp)=if let Some(x)=exponent.strip_prefix('-'){(true,x)}else{(false,exponent.strip_prefix('+').unwrap_or(exponent))};
 let (whole,fraction)=mantissa.split_once('.').unwrap_or((mantissa,""));
 let digits=format!("{whole}{fraction}");let significant=digits.trim_start_matches('0');
 if significant.is_empty(){return (false,"0".into(),"0".into())}
 let trimmed=significant.trim_end_matches('0');
 let offset=(significant.len()-trimmed.len()) as i128-fraction.len() as i128;
 (negative,trimmed.to_owned(),signed_sum(eneg,exp,offset))
}
pub fn equal(a:&Value,b:&Value)->bool{
 match (a,b){
 (Value::Number(x),Value::Number(y))=>decimal(&x.to_string())==decimal(&y.to_string()),
 (Value::Array(x),Value::Array(y))=>x.len()==y.len()&&x.iter().zip(y).all(|(a,b)|equal(a,b)),
 (Value::Object(x),Value::Object(y))=>x.len()==y.len()&&x.iter().all(|(k,a)|y.get(k).is_some_and(|b|equal(a,b))),
 _=>a==b
 }
}
fn same(a:Option<&Value>,b:Option<&Value>)->bool{match(a,b){(None,None)=>true,(Some(a),Some(b))=>equal(a,b),_=>false}}
fn nonblank(v:&Value,max:usize)->bool{v.as_str().is_some_and(|s|!s.trim().is_empty()&&s.len()<=max)}
fn string(v:&Value,max:usize)->bool{v.as_str().is_some_and(|s|s.len()<=max)}
fn labels(v:&Value,max:usize)->bool{v.as_array().is_some_and(|a|a.len()<=100&&a.iter().all(|x|nonblank(x,max)))}
fn version(v:&Value)->bool{v.get("schema_version").and_then(Value::as_i64)==Some(1)}
fn artist_id(v:&Value)->Option<&str>{
 let id=v.get("id")?.as_str()?;
 if v.get("provider")?.as_str()!=Some("tido")||v.get("kind")?.as_str()!=Some("artist")||id.is_empty()||id.len()>240||!id.bytes().all(|b|b.is_ascii_alphanumeric()||b"._:-".contains(&b)){return None}
 Some(id)
}
fn rule_key(field:&str,r:&Value)->Option<String>{
 if field=="artist_rules"{artist_id(r.get("artist")?).map(str::to_owned)}
 else{r.get("genre")?.as_str().filter(|s|!s.trim().is_empty()).map(|s|s.trim().to_ascii_lowercase())}
}
fn supported_rule(field:&str,r:&Value)->bool{
 let Some(o)=r.as_object() else{return false};
 let allowed=if field=="artist_rules"{&["artist","display_name","action","weight"][..]}else{&["genre","action","weight"][..]};
 if o.keys().any(|k|!allowed.contains(&k.as_str())){return false}
 let valid_target=if field=="artist_rules"{r.get("artist").is_some_and(|a|a.as_object().is_some_and(|o|o.len()==3)&&artist_id(a).is_some())&&nonblank(&r["display_name"],512)}
 else{nonblank(&r["genre"],128)};
 valid_target&&match r["action"].as_str(){Some("include")=>r["weight"].as_i64().is_some_and(|w|(1..=5).contains(&w)),Some("exclude")=>!o.contains_key("weight"),_=>false}
}
fn unique(field:&str,a:&[Value])->bool{
 let mut keys=HashSet::new();a.iter().filter_map(|r|rule_key(field,r)).all(|k|keys.insert(k))
}
fn rules_new(field:&str,v:&Value)->bool{v.as_array().is_some_and(|a|a.len()<=100&&a.iter().all(|r|supported_rule(field,r))&&unique(field,a))}
fn rules_update(field:&str,old:&Value,next:&Value)->bool{
 let (Some(a),Some(b))=(old.as_array(),next.as_array())else{return false};
 if b.len()>100||!unique(field,b){return false}
 let x:Vec<_>=a.iter().filter(|r|!supported_rule(field,r)).collect();
 let y:Vec<_>=b.iter().filter(|r|!supported_rule(field,r)).collect();
 x.len()==y.len()&&x.iter().zip(y).all(|(a,b)|equal(a,b))
}
fn profile_field(k:&str,v:&Value)->bool{
 match k{"name"=>nonblank(v,256),"notes"=>string(v,4000),"artist_rules"|"genre_rules"=>rules_new(k,v),
 "legacy_artist_labels"=>labels(v,512),"legacy_genre_labels"=>labels(v,128),_=>false}
}
fn pref_field(k:&str,v:&Value)->bool{
 match k{"provider_preference"=>matches!(v.as_str(),Some("automatic"|"tido")),
 "quality_intent"=>matches!(v.as_str(),Some("automatic"|"data_saver"|"standard"|"lossless_preferred"|"hires_preferred"|"immersive_preferred")),_=>false}
}
fn object(v:&Value)->Option<&Map<String,Value>>{v.as_object()}
pub fn author_profile(v:&Value)->bool{
 let Some(o)=object(v)else{return false};
 version(v)&&!sensitive(v)&&v.to_string().len()<=32768&&["name","artist_rules","genre_rules"].iter().all(|k|o.contains_key(*k))
 &&o.iter().all(|(k,v)|k=="schema_version"||profile_field(k,v))
}
pub fn author_preferences(v:&Value)->bool{
 let Some(o)=object(v)else{return false};
 version(v)&&!sensitive(v)&&v.to_string().len()<=8*1024*1024&&o.iter().all(|(k,v)|k=="schema_version"||pref_field(k,v))
}
pub fn update_profile(old:&Value,next:&Value)->bool{update(old,next,true)}
pub fn update_preferences(old:&Value,next:&Value)->bool{update(old,next,false)}
fn update(old:&Value,next:&Value,profile:bool)->bool{
 let (Some(a),Some(b))=(object(old),object(next))else{return false};
 if !version(old)||!version(next)||sensitive(old)||sensitive(next)||next.to_string().len()>if profile{32768}else{8*1024*1024}{return false}
 if profile&&["name","artist_rules","genre_rules"].iter().any(|k|!b.contains_key(*k)){return false}
 let keys:HashSet<_>=a.keys().chain(b.keys()).collect();
 keys.into_iter().all(|k|{
 let x=a.get(k);let y=b.get(k);if same(x,y){return true}
 if k=="schema_version"{return false}
 if profile{
  if matches!(k.as_str(),"artist_rules"|"genre_rules"){return x.zip(y).is_some_and(|(a,b)|rules_update(k,a,b))}
  if !matches!(k.as_str(),"name"|"notes"|"legacy_artist_labels"|"legacy_genre_labels"){return false}
  y.map_or(k!="name",|v|profile_field(k,v))
 }else{
  matches!(k.as_str(),"provider_preference"|"quality_intent")&&y.is_none_or(|v|pref_field(k,v))
 }
 })
}

#[cfg(test)]
mod tests{
 use super::*;
 fn fixture()->Value{serde_json::from_str(include_str!("../tests/fixtures/taste-preferences-v1.json")).unwrap()}
 #[test]
 fn exact_decimal_and_structural_equality(){
  for (a,b) in [("0","-0"),("1.00","1e0"),("100","1e2"),("0.001","1e-3"),("9007199254740993","9007199254740993.0"),("10e9999999999999999999999999","1e10000000000000000000000000"),("10e-9999999999999999999999999","1e-9999999999999999999999998")]{
   assert_eq!(decimal(a),decimal(b),"{a} {b}");
  }
  let p=|s:&str|serde_json::from_str::<Value>(s).unwrap();
  assert!(equal(&p("{\"a\":0,\"b\":[1.0]}"),&p("{\"b\":[1e0],\"a\":-0}")));
  assert!(!equal(&p("9007199254740992"),&p("9007199254740993")));
  assert!(!equal(&json!({}),&json!({"a":null})));
  assert!(!equal(&json!([1,2]),&json!([2,1])));
 }
 #[test]
 fn quarantine_projection_and_cleanup(){
  let old=json!({"schema_version":1,"accountToken":"SYNTHETIC","x":[{"ACCOUNT-TOKEN":"SYNTHETIC","safe":null}],"quality_intent":"standard"});
  assert!(sensitive(&old));let clean=cleaned(&old);assert_eq!(clean,json!({"schema_version":1,"x":[{"safe":null}],"quality_intent":"standard"}));
  let marker=project("settings".into(),"preferences".into(),7,false,old.clone());
  assert_eq!(marker,json!({"key":"settings","kind":"preferences","revision":7,"deleted":false,"metadata":null,"quarantined":true}));
  assert!(!marker.to_string().contains("SYNTHETIC"));assert!(sensitive(&old));assert!(!update_preferences(&old,&clean));
  assert!(!sensitive(&clean));assert_eq!(project("settings".into(),"preferences".into(),8,false,clean.clone())["metadata"],clean);
 }
 #[test]
 fn profile_authoring_and_opaque_preservation(){
  let p=fixture()["profile"].clone();assert!(author_profile(&p));
  for name in ["\u{205f}","\u{85}"]{let mut q=p.clone();q["name"]=json!(name);assert!(!author_profile(&q));}
  let mut q=p.clone();q["name"]=json!("é".repeat(129));assert!(!author_profile(&q));q["name"]=json!("é".repeat(128));assert!(author_profile(&q));
  let mut old=p.clone();let opaque=json!({"artist":{"provider":"tido","kind":"artist","id":"future"},"display_name":"Future","action":"include","weight":3,"future_rule":true});
  old["artist_rules"].as_array_mut().unwrap().push(opaque.clone());assert!(!author_profile(&old));
  let mut next=old.clone();next["artist_rules"][0]["weight"]=json!(5);assert!(update_profile(&old,&next));
  next["artist_rules"][1]["weight"]=json!(4);assert!(!update_profile(&old,&next));
  let mut next=old.clone();next["artist_rules"].as_array_mut().unwrap().pop();assert!(!update_profile(&old,&next));
  let mut next=old.clone();next["artist_rules"].as_array_mut().unwrap().push(opaque);assert!(!update_profile(&old,&next));
  let mut next=old.clone();next["name"]=json!("Renamed");assert!(update_profile(&old,&next));
  next.as_object_mut().unwrap().remove("name");assert!(!update_profile(&old,&next));
  let mut invalid=p.clone();invalid["artist_rules"][0]["artist"]["id"]=json!("bad id");assert!(!author_profile(&invalid));
  let mut dup=p.clone();dup["genre_rules"].as_array_mut().unwrap().push(json!({"genre":" GRUNGE ","action":"exclude"}));assert!(!author_profile(&dup));
 }
 #[test]
 fn preference_differential_preserves_unknowns(){
  assert!(author_preferences(&json!({"schema_version":1,"quality_intent":"hires_preferred"})));
  assert!(!author_preferences(&json!({"schema_version":1,"quality_intent":"MAX"})));
  assert!(!author_preferences(&json!({"schema_version":1,"extension":true})));
  let old=json!({"schema_version":1,"quality_intent":"future_quality","extension":{"n":0}});
  let mut next=old.clone();next["provider_preference"]=json!("tido");next["extension"]["n"]=serde_json::from_str("-0").unwrap();assert!(update_preferences(&old,&next));
  next["extension"]["n"]=json!(1);assert!(!update_preferences(&old,&next));
  let mut next=old.clone();next["quality_intent"]=json!("standard");assert!(update_preferences(&old,&next));
  next["schema_version"]=json!(2);assert!(!update_preferences(&old,&next));
 }
}

pub fn accept_profile(old:Option<&Value>,next:&Value)->bool{accept(old,next,true)}
pub fn accept_preferences(old:Option<&Value>,next:&Value)->bool{accept(old,next,false)}
fn accept(old:Option<&Value>,next:&Value,profile:bool)->bool{
 if sensitive(next){return false}
 let author=|v:&Value|if profile{author_profile(v)}else{author_preferences(v)};
 match old{
 None=>if next.get("schema_version").is_none(){true}else{author(next)},
 Some(previous) if previous.get("schema_version").is_none()=>{
  // Legacy editing remains available. Conversion has a separate future explicit UX/API;
  // ordinary CAS must not silently change version.
  next.get("schema_version").is_none()
 },
 Some(previous)=>if profile{update_profile(previous,next)}else{update_preferences(previous,next)}
 }
}

pub fn convert_legacy(old:&Value,next:&Value,profile:bool)->bool{
 let Some(o)=old.as_object()else{return false};
 let reserved:&[&str]=if profile{&["schema_version","artist_rules","genre_rules","legacy_artist_labels","legacy_genre_labels"]}else{&["schema_version","provider_preference","quality_intent"]};
 if sensitive(old)||sensitive(next)||reserved.iter().any(|k|o.contains_key(*k)){return false}
 let mut expected=old.clone();expected["schema_version"]=json!(1);
 if profile{
  if !nonblank(&old["name"],256){return false}
  if old.get("notes").is_some_and(|v|!string(v,4000)){return false}
  expected["artist_rules"]=json!([]);expected["genre_rules"]=json!([]);
  for (source,target,max) in [("artists","legacy_artist_labels",512),("genres","legacy_genre_labels",128)]{
   if let Some(v)=old.get(source){
    if v.as_array().is_some_and(|a|a.iter().all(Value::is_string)){
     if !labels(v,max){return false}
     expected[target]=v.clone();
    }
   }
  }
 }
 equal(&expected,next)&&next.to_string().len()<=if profile{32768}else{8*1024*1024}
}
#[cfg(test)]
#[test]
fn explicit_legacy_conversion_preserves_data(){
 let old=json!({"name":"Legacy","artists":["Example"],"genres":["grunge"],"future":{"n":1}});
 let mut new=old.clone();new["schema_version"]=json!(1);new["artist_rules"]=json!([]);new["genre_rules"]=json!([]);new["legacy_artist_labels"]=json!(["Example"]);new["legacy_genre_labels"]=json!(["grunge"]);
 assert!(convert_legacy(&old,&new,true));assert!(!accept_profile(Some(&old),&new));new["future"]=json!(null);assert!(!convert_legacy(&old,&new,true));
 let old=json!({"quality":"atmos","provider":"tido"});let mut new=old.clone();new["schema_version"]=json!(1);assert!(convert_legacy(&old,&new,false));new["quality_intent"]=json!("immersive_preferred");assert!(!convert_legacy(&old,&new,false));
}
