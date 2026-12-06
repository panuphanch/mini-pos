//! สมพร's read-only mini-pos feed (contract fixed upstream in somporn#409;
//! see the parent spec #28). Mirrors `sheets::client`: a client trait so sync
//! code and tests can swap the HTTP implementation for a stub.
// `get_batch` and the snapshot types are consumed by the สมพร sync flow in a
// later ticket; until then only the connection test uses this module.
#![allow(dead_code)]

pub mod client;
pub mod types;
