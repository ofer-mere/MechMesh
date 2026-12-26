//! MechMesh: running parts, in this process or in a child, with limits in real time.
//!
//! This is the only crate that starts a process, and the home of the trust store. It knows nothing about links, the order
//! of steps or what a message means. Work package M1-W3 fills it in.

#![forbid(unsafe_code)]
