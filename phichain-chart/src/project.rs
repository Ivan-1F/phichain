use crate::serialization::PhichainChart;
use anyhow::Context;
#[cfg(feature = "bevy")]
use bevy::ecs::reflect::ReflectComponent;
use serde::{Deserialize, Serialize};
use std::ffi::OsStr;
use std::fs::File;
use std::path::{Path, PathBuf};
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[cfg_attr(
    feature = "bevy",
    derive(bevy::prelude::Component, bevy::prelude::Reflect)
)]
#[cfg_attr(feature = "bevy", component(immutable))]
#[cfg_attr(feature = "bevy", reflect(Component, Clone, PartialEq, Debug))]
pub struct ProjectMeta {
    pub composer: String,
    pub charter: String,
    pub illustrator: String,
    pub name: String,
    pub level: String,
}

#[derive(Error, Debug)]
pub enum OpenProjectError {
    #[error("missing {0} file")]
    MissingFile(&'static str),
}

#[derive(Error, Debug)]
pub enum ReadMetaError {
    #[error("cannot open meta.json")]
    CannotOpen(#[from] std::io::Error),
    #[error("invalid meta.json")]
    Invalid(#[from] serde_json::Error),
}

/// A project directory that contains a chart, a music file and metadata
#[cfg_attr(feature = "bevy", derive(bevy::prelude::Resource))]
#[derive(Debug, Clone)]
pub struct Project {
    root: PathBuf,
    music: PathBuf,
    illustration: Option<PathBuf>,
}

const CHART_FILE: &str = "chart.json";
const META_FILE: &str = "meta.json";
const MUSIC_EXTENSIONS: &[&str] = &["wav", "mp3", "ogg", "flac"];
const ILLUSTRATION_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg"];

impl Project {
    pub fn open(root: PathBuf) -> Result<Self, OpenProjectError> {
        if !root.join(CHART_FILE).is_file() {
            return Err(OpenProjectError::MissingFile("chart.json"));
        }
        let music = find_file(&root, "music", MUSIC_EXTENSIONS)
            .ok_or(OpenProjectError::MissingFile("music.[wav|mp3|ogg|flac]"))?;
        if !root.join(META_FILE).is_file() {
            return Err(OpenProjectError::MissingFile("meta.json"));
        }
        let illustration = find_file(&root, "illustration", ILLUSTRATION_EXTENSIONS);

        Ok(Self {
            root,
            music,
            illustration,
        })
    }

    /// Create a project in `root` by copying the media files and writing the metadata and chart
    pub fn create(
        root: PathBuf,
        music: &Path,
        illustration: Option<&Path>,
        meta: &ProjectMeta,
        chart: &PhichainChart,
    ) -> anyhow::Result<Self> {
        std::fs::copy(music, media_target(&root, "music", music))
            .context("Failed to copy music file")?;
        if let Some(illustration) = illustration {
            std::fs::copy(
                illustration,
                media_target(&root, "illustration", illustration),
            )
            .context("Failed to copy illustration file")?;
        }
        std::fs::write(root.join(META_FILE), serde_json::to_string_pretty(meta)?)
            .context("Failed to write meta")?;
        std::fs::write(root.join(CHART_FILE), serde_json::to_string_pretty(chart)?)
            .context("Failed to write chart")?;

        Ok(Self::open(root)?)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn chart_path(&self) -> PathBuf {
        self.root.join(CHART_FILE)
    }

    pub fn meta_path(&self) -> PathBuf {
        self.root.join(META_FILE)
    }

    pub fn music_path(&self) -> &Path {
        &self.music
    }

    pub fn illustration_path(&self) -> Option<&Path> {
        self.illustration.as_deref()
    }

    pub fn read_meta(&self) -> Result<ProjectMeta, ReadMetaError> {
        let file = File::open(self.meta_path())?;
        Ok(serde_json::from_reader(file)?)
    }
}

/// Path for a media file copied into the project, keeping the source extension
fn media_target(root: &Path, name: &str, source: &Path) -> PathBuf {
    let mut target = root.join(name);
    if let Some(extension) = source.extension() {
        target.set_extension(extension);
    }
    target
}

fn find_file(root: &Path, name: &str, allowed_extensions: &[&str]) -> Option<PathBuf> {
    std::fs::read_dir(root)
        .ok()?
        .filter_map(Result::ok)
        .map(|x| x.path())
        .find(|path| {
            path.is_file()
                && path
                    .file_stem()
                    .is_some_and(|stem| stem.eq_ignore_ascii_case(OsStr::new(name)))
                && path.extension().is_some_and(|ext| {
                    allowed_extensions
                        .iter()
                        .any(|allowed| ext.eq_ignore_ascii_case(OsStr::new(allowed)))
                })
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn sample_meta() -> ProjectMeta {
        ProjectMeta {
            name: "Test Song".to_string(),
            composer: "Test Composer".to_string(),
            charter: "Test Charter".to_string(),
            illustrator: "Test Illustrator".to_string(),
            level: "IN Lv.15".to_string(),
        }
    }

    fn write_project(dir: &Path, files: &[&str]) {
        for file in files {
            let contents = match *file {
                "chart.json" => serde_json::to_string(&PhichainChart::default()).unwrap(),
                "meta.json" => serde_json::to_string(&sample_meta()).unwrap(),
                _ => String::new(),
            };
            std::fs::write(dir.join(file), contents).unwrap();
        }
    }

    #[test]
    fn test_create_project_with_music_only() {
        let tmp = TempDir::new().unwrap();
        let project_dir = tmp.path().join("my_project");
        std::fs::create_dir(&project_dir).unwrap();
        let music_file = tmp.path().join("song.wav");
        std::fs::write(&music_file, b"").unwrap();
        let chart = PhichainChart::new(120.0, Default::default(), vec![Default::default()]);

        let project = Project::create(
            project_dir.clone(),
            &music_file,
            None,
            &sample_meta(),
            &chart,
        )
        .unwrap();

        assert_eq!(project.music_path(), project_dir.join("music.wav"));
        assert!(project.illustration_path().is_none());
        assert_eq!(project.read_meta().unwrap(), sample_meta());
        let saved =
            PhichainChart::from_json_str(&std::fs::read_to_string(project.chart_path()).unwrap())
                .unwrap();
        assert_eq!(saved.offset.0, 120.0);
        assert_eq!(saved.lines.len(), 1);
    }

    #[test]
    fn test_create_project_with_illustration() {
        let tmp = TempDir::new().unwrap();
        let project_dir = tmp.path().join("my_project");
        std::fs::create_dir(&project_dir).unwrap();
        let music_file = tmp.path().join("song.mp3");
        let illustration_file = tmp.path().join("cover.png");
        std::fs::write(&music_file, b"").unwrap();
        std::fs::write(&illustration_file, b"").unwrap();

        let project = Project::create(
            project_dir.clone(),
            &music_file,
            Some(&illustration_file),
            &sample_meta(),
            &PhichainChart::default(),
        )
        .unwrap();

        assert_eq!(project.music_path(), project_dir.join("music.mp3"));
        assert_eq!(
            project.illustration_path(),
            Some(project_dir.join("illustration.png").as_path())
        );
    }

    #[test]
    fn test_create_project_missing_music_file() {
        let tmp = TempDir::new().unwrap();
        let project_dir = tmp.path().join("my_project");
        std::fs::create_dir(&project_dir).unwrap();

        let result = Project::create(
            project_dir,
            &tmp.path().join("nonexistent.wav"),
            None,
            &sample_meta(),
            &PhichainChart::default(),
        );
        assert!(result.is_err());
    }

    #[test]
    fn test_open_project_with_mixed_case_media_names() {
        let tmp = TempDir::new().unwrap();
        write_project(
            tmp.path(),
            &["chart.json", "meta.json", "MuSiC.WaV", "illustration.JPG"],
        );

        let project = Project::open(tmp.path().to_path_buf()).unwrap();

        assert_eq!(project.music_path(), tmp.path().join("MuSiC.WaV"));
        assert_eq!(
            project.illustration_path(),
            Some(tmp.path().join("illustration.JPG").as_path())
        );
    }

    #[test]
    fn test_open_project_missing_music() {
        let tmp = TempDir::new().unwrap();
        write_project(tmp.path(), &["chart.json", "meta.json"]);

        assert!(matches!(
            Project::open(tmp.path().to_path_buf()),
            Err(OpenProjectError::MissingFile(_))
        ));
    }

    #[test]
    fn test_open_project_missing_chart() {
        let tmp = TempDir::new().unwrap();
        write_project(tmp.path(), &["meta.json", "music.wav"]);

        assert!(matches!(
            Project::open(tmp.path().to_path_buf()),
            Err(OpenProjectError::MissingFile("chart.json"))
        ));
    }
}
