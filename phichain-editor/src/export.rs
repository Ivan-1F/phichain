use crate::action::ActionRegistrationExt;
use crate::file::{pick_folder, FilePickingAppExt, PickedFile};
use crate::hotkey::modifier::Modifier;
use crate::hotkey::Hotkey;
use crate::notification::{ToastsExt, ToastsStorage};
use crate::project::Project;
use anyhow::Context;
use bevy::prelude::{App, KeyCode, On, Plugin, Res, ResMut, Result, Single, World};
use phichain_chart::project::ProjectMeta;
use phichain_chart::serialization::PhichainChart;
use phichain_format::official::OfficialChart;
use phichain_format::official::OfficialOutputOptions;
use phichain_format::rpe::RpeChart;
use phichain_format::ChartFormat;
use rfd::FileDialog;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use zip::write::SimpleFileOptions;

struct ExportOfficialPick;
struct ExportRpePick;

pub struct ExportPlugin;

impl Plugin for ExportPlugin {
    fn build(&self, app: &mut App) {
        app.register_picking_event::<ExportOfficialPick>()
            .register_picking_event::<ExportRpePick>()
            .add_observer(export_official_observer)
            .add_observer(export_rpe_observer)
            .add_heavy_action(
                "phichain.export_as_official",
                export_as_official_system,
                Some(Hotkey::new(
                    KeyCode::KeyO,
                    vec![Modifier::Control, Modifier::Shift],
                )),
            )
            .add_heavy_action("phichain.export_as_rpe", export_as_rpe_system, None);
    }
}

fn export_as_official_system(world: &mut World) -> Result {
    pick_folder::<ExportOfficialPick>(world, FileDialog::new());

    Ok(())
}

fn export_as_rpe_system(world: &mut World) -> Result {
    pick_folder::<ExportRpePick>(world, FileDialog::new());

    Ok(())
}

/// Generates the export path under a path, ensuring the path does not already exist
fn get_export_path(path: &Path, index: usize) -> Option<PathBuf> {
    if index >= 10 {
        None
    } else {
        let zip_path = path.join(if index == 0 {
            "chart.zip".to_string()
        } else {
            format!("chart({index}).zip")
        });

        if zip_path.exists() {
            get_export_path(path, index + 1)
        } else {
            Some(zip_path)
        }
    }
}

fn export(
    path: &Path,
    project: &Project,
    meta: &ProjectMeta,
    chart_string: &str,
) -> anyhow::Result<PathBuf> {
    let zip_path = get_export_path(path, 0).context("Failed to get export path")?;

    let file = fs::File::create(&zip_path)?;

    let mut zip = zip::ZipWriter::new(file);

    zip.start_file("chart.json", SimpleFileOptions::default())?;
    zip.write_all(chart_string.as_bytes())?;

    let mut info_txt = format!(
        "#
Name: {}
Level: {}
Composer: {}
Illustrator: {}
Charter: {}
",
        meta.name, meta.level, meta.composer, meta.illustrator, meta.charter
    );

    if let Some(illustration_path) = project.path.illustration_path() {
        let filename = illustration_path
            .file_name()
            .context("Failed to get filename of illustration")?
            .to_str()
            .context("Failed to convert illustration filename to str")?;
        info_txt.push_str(format!("Picture: {}\n", filename).as_str());

        zip.start_file(filename, SimpleFileOptions::default())?;
        let mut illustration_file = fs::File::open(illustration_path)?;
        let mut illustration_data = Vec::new();
        illustration_file.read_to_end(&mut illustration_data)?;
        zip.write_all(&illustration_data)?;
    }

    if let Some(music_path) = project.path.music_path() {
        let filename = music_path
            .file_name()
            .context("Failed to get filename of music")?
            .to_str()
            .context("Failed to convert music filename to str")?;
        info_txt.push_str(format!("Song: {}\n", filename).as_str());

        zip.start_file(filename, SimpleFileOptions::default())?;
        let mut music_file = fs::File::open(music_path)?;
        let mut music_data = Vec::new();
        music_file.read_to_end(&mut music_data)?;
        zip.write_all(&music_data)?;
    }

    zip.start_file("info.txt", SimpleFileOptions::default())?;

    zip.write_all(info_txt.as_bytes())?;

    zip.finish()?;

    Ok(zip_path)
}

fn read_project_chart(project: &Project) -> anyhow::Result<PhichainChart> {
    let json = fs::read_to_string(project.path.chart_path())?;
    Ok(PhichainChart::from_json_str(&json)?)
}

fn export_official(
    path: &Path,
    project: &Project,
    meta: &ProjectMeta,
) -> anyhow::Result<PathBuf> {
    let chart = read_project_chart(project)?;
    let official = OfficialChart::from_phichain(chart, &OfficialOutputOptions::default())?;

    export(path, project, meta, &serde_json::to_string(&official)?)
}

fn export_official_observer(
    event: On<PickedFile<ExportOfficialPick>>,
    project: Res<Project>,
    meta: Single<&ProjectMeta>,
    mut toasts: ResMut<ToastsStorage>,
) {
    let Some(ref path) = event.event().path else {
        return;
    };

    match export_official(path, &project, &meta) {
        Ok(path) => {
            toasts.success(t!("export.official.success", path = path.to_string_lossy()));
        }
        Err(error) => {
            toasts.error(t!("export.official.failed", error = error));
        }
    }
}

fn export_rpe(path: &Path, project: &Project, meta: &ProjectMeta) -> anyhow::Result<PathBuf> {
    let chart = read_project_chart(project)?;
    let rpe = RpeChart::from_phichain(chart, &())?;

    export(path, project, meta, &serde_json::to_string(&rpe)?)
}

fn export_rpe_observer(
    event: On<PickedFile<ExportRpePick>>,
    project: Res<Project>,
    meta: Single<&ProjectMeta>,
    mut toasts: ResMut<ToastsStorage>,
) {
    let Some(ref path) = event.event().path else {
        return;
    };

    match export_rpe(path, &project, &meta) {
        Ok(path) => {
            toasts.success(t!("export.rpe.success", path = path.to_string_lossy()));
        }
        Err(error) => {
            toasts.error(t!("export.rpe.failed", error = error));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::ProjectPath;
    use tempfile::TempDir;

    const V6_CHART: &str = r#"{
      "format": 6,
      "offset": 0.0,
      "bpm_list": [
        { "beat": [0, 0, 1], "bpm": 120.0, "time": 0.0 }
      ],
      "lines": [
        {
          "name": "line",
          "notes": [
            { "kind": "tap", "above": true, "beat": [0, 0, 1], "x": 0.0, "speed": 1.0 },
            { "kind": "tap", "above": true, "beat": [1, 0, 1], "x": 100.0, "speed": 1.0 }
          ],
          "events": [],
          "children": [],
          "curve_note_tracks": [
            { "from": 0, "to": 1, "kind": "drag", "density": 16, "curve": { "type": "linear" } }
          ]
        }
      ]
    }"#;

    #[test]
    fn export_official_reads_v6_project_without_resaving() {
        let temp = TempDir::new().unwrap();
        let project_dir = temp.path().join("project");
        let export_dir = temp.path().join("export");
        fs::create_dir_all(&project_dir).unwrap();
        fs::create_dir_all(&export_dir).unwrap();
        fs::write(project_dir.join("chart.json"), V6_CHART).unwrap();
        let project = Project {
            path: ProjectPath(project_dir),
        };

        let zip_path = export_official(&export_dir, &project, &ProjectMeta::default()).unwrap();

        let mut archive = zip::ZipArchive::new(fs::File::open(zip_path).unwrap()).unwrap();
        let chart = archive.by_name("chart.json").unwrap();
        let chart: OfficialChart = serde_json::from_reader(chart).unwrap();
        assert_eq!(chart.lines.len(), 1);
        let line = &chart.lines[0];
        assert_eq!(line.move_events[0].start_x, 0.5);
        assert_eq!(line.move_events[0].start_y, 0.5);
        assert_eq!(line.rotate_events[0].start, 0.0);
        assert_eq!(line.opacity_events[0].start, 0.0);
        assert!(line.speed_events[0].value > 0.0);
        assert_eq!(
            fs::read_to_string(project.path.chart_path()).unwrap(),
            V6_CHART
        );
    }
}
