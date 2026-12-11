//! The routers a server trades visitors with outside calls, in its routing table (decision 0167): the team's servers
//! forwarding here (a move's source, an edge server), those it forwards to (a move's target, a server its edge passes
//! to) and the other servers serving a production it runs (decision 0178), each with its router's address and key, so a forwarded visitor goes over the channel between them and an
//! edge server's PROXY header is signed with its key. A server whose agent has said no key is left out, and believed by
//! its address alone, as routers were before keys.

use std::collections::BTreeSet;
use std::net::IpAddr;

use weft_contracts::{CallServer, RouteMove, RoutingTable};
use weft_domain::ServerRecord;

/// The servers among `records` that `table` forwards visitors to or takes them from, each with its router's key.
pub(super) fn routers(table: &RoutingTable, records: &[ServerRecord]) -> Vec<CallServer> {
    let mut traded: BTreeSet<IpAddr> = table.forwarders.iter().copied().collect();
    traded.extend(table.every_route().filter_map(|route| match route.moving {
        Some(RouteMove::Forwarding { to, .. }) => Some(to),
        _ => None,
    }));
    traded.extend(table.edge.iter().flat_map(|edge| edge.passes.iter().map(|pass| pass.to)));
    traded.extend(table.every_route().flat_map(|route| route.servers.iter().map(|server| server.address)));
    let mut routers: Vec<CallServer> = records
        .iter()
        .filter_map(|record| {
            let address = record.address.filter(|address| traded.contains(address))?;
            Some(CallServer { id: record.id.to_string(), address, router_key: record.router_key.clone()? })
        })
        .collect();
    routers.sort_by(|a, b| a.id.cmp(&b.id));
    routers
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use weft_contracts::{EdgePass, EdgeRole, HostRoute, RouteEnvironment};
    use weft_domain::{AgentReport, ServerId, TeamId, Timestamp};

    use super::*;

    fn server(id: &str, address: [u8; 4], key: Option<&str>) -> ServerRecord {
        let mut report = AgentReport::new("0.3.0", Some(4096));
        report.cpus = Some(2);
        report.address = Some(IpAddr::from(address));
        report.router_key = key.map(|key| format!("ed25519:{}", key.repeat(32)));
        let (id, team) = (ServerId::parse(id).unwrap(), TeamId::parse("team_a").unwrap());
        ServerRecord {
            labels: BTreeSet::new(),
            ..ServerRecord::new(id, team, &report, Timestamp::from_millis(0))
        }
    }

    fn moving(to: [u8; 4]) -> HostRoute {
        HostRoute {
            host: "shop.weft.test".to_owned(),
            project: "prj_shop".to_owned(),
            revision: "rev_1".to_owned(),
            environment: RouteEnvironment::Production,
            freeze_after_seconds: None,
            moving: Some(RouteMove::Forwarding { id: "mov_1".to_owned(), to: IpAddr::from(to) }),
            spread_from: None,
            servers: Vec::new(),
        }
    }

    #[test]
    fn names_the_servers_forwarding_here_forwarded_to_and_passed_to_with_their_keys() {
        let records = [
            server("srv_from", [198, 51, 100, 1], Some("a1")),
            server("srv_to", [198, 51, 100, 2], Some("b2")),
            server("srv_passed", [198, 51, 100, 3], Some("c3")),
            server("srv_else", [198, 51, 100, 4], Some("d4")),
        ];
        let table = RoutingTable {
            routes: vec![moving([198, 51, 100, 2])],
            forwarders: vec![IpAddr::from([198, 51, 100, 1])],
            edge: Some(EdgeRole {
                address: IpAddr::from([203, 0, 113, 50]),
                passes: vec![EdgePass {
                    host: "a.weft.test".to_owned(),
                    to: IpAddr::from([198, 51, 100, 3]),
                }],
            }),
            ..RoutingTable::default()
        };
        let named: Vec<_> = routers(&table, &records).into_iter().map(|router| router.id).collect();
        assert_eq!(named, ["srv_from", "srv_passed", "srv_to"], "never a server it trades nothing with");
        let from = routers(&table, &records).into_iter().find(|router| router.id == "srv_from").unwrap();
        assert_eq!(from.router_key, format!("ed25519:{}", "a1".repeat(32)));
        assert_eq!(from.address, IpAddr::from([198, 51, 100, 1]));
    }

    #[test]
    fn leaves_out_a_server_whose_agent_has_said_no_key_so_it_is_believed_as_before() {
        let records = [server("srv_old", [198, 51, 100, 1], None)];
        let table =
            RoutingTable { forwarders: vec![IpAddr::from([198, 51, 100, 1])], ..RoutingTable::default() };
        assert_eq!(routers(&table, &records), Vec::new());
    }

    #[test]
    fn names_every_other_server_serving_a_production_it_runs() {
        let records = [
            server("srv_home", [198, 51, 100, 1], Some("a1")),
            server("srv_else", [198, 51, 100, 4], Some("d4")),
        ];
        let mut route = moving([198, 51, 100, 9]);
        route.moving = None;
        route.servers = vec![weft_contracts::RouteServer {
            id: "srv_home".to_owned(),
            address: IpAddr::from([198, 51, 100, 1]),
            runs: vec!["rev_1".to_owned()],
        }];
        let table = RoutingTable { routes: vec![route], ..RoutingTable::default() };
        let named: Vec<_> = routers(&table, &records).into_iter().map(|router| router.id).collect();
        assert_eq!(named, ["srv_home"], "the home its router sends on to, with its key");
    }

    #[test]
    fn names_a_private_projects_move_target_too() {
        let records = [server("srv_to", [198, 51, 100, 2], Some("b2"))];
        let table = RoutingTable { private: vec![moving([198, 51, 100, 2])], ..RoutingTable::default() };
        assert_eq!(routers(&table, &records).len(), 1);
    }
}
