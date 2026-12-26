//! The real server and real computers, each a program of its own on this one: how
//! they join and come back, and what runs on them.

#[cfg(unix)]
mod jobs;
mod joining;
mod working;
#[cfg(unix)]
mod workflows;
