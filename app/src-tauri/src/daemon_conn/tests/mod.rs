//! The supervisor against real socket servers on a throwaway endpoint, with
//! a launcher that stands in for starting skeind.

mod fixture;
mod lifecycle;
mod link;
mod restart;
mod single_connection;
mod stopping;
mod supervisor;
