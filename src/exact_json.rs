//! Preserve literal objects whose keys resemble serde_json's internal Number tag.
//! Only lexical numeric tokens are passed to Number's deserializer.
use serde::{Deserialize,Deserializer};
use serde_json::{Value,Map,Number,value::RawValue};
use std::collections::BTreeMap;

pub fn parse(raw:&str)->Result<Value,serde_json::Error>{parse_inner(raw,0)}
fn parse_inner(raw:&str,depth:usize)->Result<Value,serde_json::Error>{
 if depth>128{return Err(serde_json::Error::io(std::io::Error::new(std::io::ErrorKind::InvalidData,"JSON nesting limit")));}
 let raw=raw.trim();
 match raw.as_bytes().first(){
  Some(b'{')=>{
   let fields:BTreeMap<String,Box<RawValue>>=serde_json::from_str(raw)?;
   let mut out=Map::new();
   for (k,v) in fields{out.insert(k,parse_inner(v.get(),depth+1)?);}
   Ok(Value::Object(out))
  }
  Some(b'[')=>{
   let items:Vec<Box<RawValue>>=serde_json::from_str(raw)?;
   items.into_iter().map(|v|parse_inner(v.get(),depth+1)).collect::<Result<Vec<_>,_>>().map(Value::Array)
  }
  Some(b'-'|b'0'..=b'9')=>serde_json::from_str::<Number>(raw).map(Value::Number),
  _=>serde_json::from_str::<Value>(raw)
 }
}
pub fn deserialize<'de,D:Deserializer<'de>>(d:D)->Result<Value,D::Error>{
 let raw=Box::<RawValue>::deserialize(d)?;
 parse(raw.get()).map_err(serde::de::Error::custom)
}
#[cfg(test)]
mod tests{
 use super::*;
 #[test]
 fn exact_objects_and_numbers(){
  let v=parse(include_str!("../tests/fixtures/exact-metadata.json")).unwrap();
  assert!(v["extension"].is_object());
  assert_eq!(v["extension"]["$serde_json::private::Number"],"9007199254740993");
  assert!(v["nested"][0].is_object());assert!(v["nested"][1].is_number());
  assert_eq!(v["nested"][1].to_string(),"9007199254740993");
  assert_eq!(v["nested"][2].to_string(),"1.00000000000000000001");
  assert!(crate::taste::equal(&v,&parse(&v.to_string()).unwrap()));
  let wrapped=serde_json::json!({"metadata":v.clone()});
  assert!(wrapped["metadata"]["extension"].is_object());
  assert!(parse(&serde_json::to_string(&wrapped).unwrap()).unwrap()["metadata"]["extension"].is_object());
  assert!(!crate::taste::equal(&v["extension"],&v["nested"][1]));
 }
}
