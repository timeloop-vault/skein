//! The supervisor against real socket servers on a throwaway endpoint, with
//! a launcher that stands in for starting skeind.

mod fixture;
mod lifecycle;
mod link;
mod logging;
mod remote;
mod remote_outcomes;
mod reply_path;
mod restart;
mod set;
mod single_connection;
mod stopping;
mod supervisor;
mod two_daemons;
