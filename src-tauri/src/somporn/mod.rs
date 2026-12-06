//! สมพร's read-only mini-pos feed (contract fixed upstream in somporn#409;
//! see the parent spec #28). Mirrors `sheets::client`: a client trait so sync
//! code and tests can swap the HTTP implementation for a stub.

pub mod client;
pub mod types;
