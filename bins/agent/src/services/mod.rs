//! A team's marketplace services on this server (decisions 0214 and 2051).

#[cfg_attr(not(test), expect(dead_code, reason = "nothing starts or removes a service yet (#2066, #2067)"))]
mod folders;
#[cfg_attr(not(test), expect(dead_code, reason = "nothing looks yet: what starts a service will"))]
mod health;
#[cfg_attr(not(test), expect(dead_code, reason = "nothing starts a service yet (#2066)"))]
mod image;
pub(crate) mod ports;
