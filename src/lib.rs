#[cfg(test)]
extern crate self as dispersion;
#[cfg(test)]
#[path = "../tests/common/mod.rs"]
mod common;
pub mod admission;
pub mod capture;
pub mod correlation;
pub mod factor;
pub mod hedge;
pub mod inputs;
pub mod ib;
pub mod market;
pub mod pnl;
pub mod quality;
pub mod report;
pub mod risk;
pub mod scenario;
pub mod selection;
pub mod shock;
pub mod turnover;
pub mod vol;
