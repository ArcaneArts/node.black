//! The real server and real computers, each a program of its own on this one: how
//! they join and come back, and what runs on them.

#[cfg(unix)]
mod attack;
#[cfg(unix)]
mod files;
#[cfg(unix)]
mod jobs;
mod joining;
#[cfg(unix)]
mod screen;
#[cfg(unix)]
mod terminal;
#[cfg(unix)]
mod workflows;
mod working;
