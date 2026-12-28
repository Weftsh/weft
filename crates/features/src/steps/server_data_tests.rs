use std::time::Duration;

use super::ServerData;

/// A build still being kept as its scenario ended was noted to send again, which made the server's folder anew.
#[test]
fn the_folder_goes_only_once_what_its_agent_started_has_ended() {
    let mut data = ServerData::new("weft-features-beside");
    let folder = data.path().to_owned();
    let beside = weft_agent::Beside::default();
    data.wait_for(beside.clone());
    let (note, (tell, told)) = (folder.join("keeping/prj_1"), std::sync::mpsc::channel());
    std::fs::create_dir(folder.join("keeping")).unwrap();
    beside.start(move || {
        std::thread::sleep(Duration::from_millis(200));
        tell.send(note.parent().is_some_and(std::path::Path::exists)).unwrap();
        std::fs::create_dir_all(&note).unwrap();
    });
    drop(data);
    assert_eq!(
        told.try_recv(),
        Ok(true),
        "the folder went, or its drop returned, before the thread had written"
    );
    assert!(!folder.exists(), "{} was made again", folder.display());
}
