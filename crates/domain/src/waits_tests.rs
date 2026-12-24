use super::*;

fn project(name: &str) -> ProjectId {
    ProjectId::parse(&format!("prj_{name}")).unwrap()
}

fn server(id: &str) -> ServerId {
    ServerId::parse(id).unwrap()
}

fn behind(works_on: WorksOn, before: usize) -> Behind {
    Behind { server: server("srv_1"), works_on, before, could_build: None }
}

/// Whoever asks may see every project but `prj_secret`.
fn said(behind: &Behind, bucket: bool) -> String {
    behind.said(bucket, |project| {
        let name = project.as_str().trim_start_matches("prj_");
        (name != "secret").then(|| name.to_owned())
    })
}

#[test]
fn says_what_its_server_is_at_work_on_and_how_many_come_first() {
    for (works_on, before, words) in [
        (WorksOn::Build(project("blog")), 0, "srv_1 is building blog, and this build is next in line"),
        (
            WorksOn::Build(project("blog")),
            1,
            "srv_1 is building blog, and 1 more build comes before this one",
        ),
        (
            WorksOn::Build(project("blog")),
            2,
            "srv_1 is building blog, and 2 more builds come before this one",
        ),
        (
            WorksOn::Command(project("blog")),
            0,
            "srv_1 is running a command for blog, and this build is next in line",
        ),
        (
            WorksOn::EarlierDeploy(project("shop")),
            0,
            "srv_1 is building an earlier deploy of shop, and this build is next in line",
        ),
    ] {
        assert_eq!(said(&behind(works_on, before), false), words);
    }
}

#[test]
fn says_a_bucket_would_help_only_while_there_is_none_and_a_server_could_build_it() {
    let alone = behind(WorksOn::Build(project("blog")), 0);
    let helped = Behind { could_build: Some(server("srv_2")), ..alone.clone() };
    assert_eq!(
        said(&helped, false),
        "srv_1 is building blog, and this build is next in line. With a bucket connected \
         (`weft storage connect`), srv_2 could build it now"
    );
    assert_eq!(said(&helped, true), said(&alone, true));
    assert_eq!(said(&alone, false), "srv_1 is building blog, and this build is next in line");
}

#[test]
fn never_names_a_project_that_whoever_asks_may_not_see() {
    for works_on in [WorksOn::Build(project("secret")), WorksOn::Command(project("secret"))] {
        let words = said(&behind(works_on, 0), false);
        assert!(words.contains("another app") && !words.contains("secret"), "{words}");
    }
}
