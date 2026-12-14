#[cfg(test)]
extern crate self as dispersion;
#[cfg(test)]
#[path = "../tests/common/mod.rs"]
mod common;
pub mod hedge;
pub mod ib;
pub mod liquidity;
pub mod market;
pub mod pnl;
pub mod rebalance;
pub mod report;
pub mod risk;
pub mod selection;
pub mod shock;
pub mod turnover;
pub mod vol;
pub mod walk;
