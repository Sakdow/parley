use crate::{RepoId, Timestamp, WorkspaceId};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// A named set of repositories. A window shows one workspace.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Workspace {
    pub id: WorkspaceId,
    pub name: String,
    pub repos: Vec<RepoId>,
    pub opened_at: Timestamp,
    #[serde(default)]
    pub look: WorkspaceLook,
}

/// How a window shows its workspace, so the user knows where they are at a glance. Each part that the user did not
/// choose comes from the name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkspaceLook {
    /// One of the five hues of the marks, from 0.
    pub hue: Option<u8>,
    /// The scene of the band, by its name. An unknown name shows the first scene.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scene: Option<String>,
    /// What the release draws in the band. [`Art::None`] without a scene leaves the band plain.
    pub art: Option<Art>,
    /// Another emblem from the same name. 0 is the emblem of the name.
    pub emblem: u32,
    /// A thin line in the hue along the top of the window.
    pub top_line: bool,
    /// An image of the user in place of the emblem.
    pub emblem_image: Option<Picture>,
    /// An image of the user in place of the scene of the band.
    pub band_image: Option<Picture>,
    /// The image of the user while the band shows a scene, so the user goes back to it with one click.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kept_image: Option<Picture>,
}

impl Default for WorkspaceLook {
    fn default() -> Self {
        Self {
            hue: None,
            scene: None,
            art: None,
            emblem: 0,
            top_line: true,
            emblem_image: None,
            band_image: None,
            kept_image: None,
        }
    }
}

impl WorkspaceLook {
    pub fn image(&self, slot: ImageSlot) -> Option<&Picture> {
        match slot {
            ImageSlot::Emblem => self.emblem_image.as_ref(),
            ImageSlot::Band => self.band_image.as_ref(),
        }
    }

    pub fn image_mut(&mut self, slot: ImageSlot) -> &mut Option<Picture> {
        match slot {
            ImageSlot::Emblem => &mut self.emblem_image,
            ImageSlot::Band => &mut self.band_image,
        }
    }

    /// The copies of the images that this look needs.
    pub fn files(&self) -> impl Iterator<Item = &Path> {
        let images = [&self.emblem_image, &self.band_image, &self.kept_image];
        images.into_iter().flatten().map(|picture| picture.file.as_path())
    }

    /// The image of the user for the band, shown or not.
    pub fn own(&self) -> Option<&Picture> {
        self.band_image.as_ref().or(self.kept_image.as_ref())
    }

    pub fn own_mut(&mut self) -> Option<&mut Picture> {
        self.band_image.as_mut().or(self.kept_image.as_mut())
    }

    /// The band shows something else. The image of the user stays behind it.
    pub fn keep_image(&mut self) {
        if let Some(image) = self.band_image.take() {
            self.kept_image = Some(image);
        }
    }

    /// The band shows the image of the user again.
    pub fn show_image(&mut self) {
        if let Some(image) = self.kept_image.take() {
            self.band_image = Some(image);
        }
    }
}

/// Where an image of the user goes in the look of a workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageSlot {
    Emblem,
    Band,
}

/// An image of the user, and how it sits in its frame. The image covers the frame at 100 %.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Picture {
    /// The copy in the folder of the engine. It stays when the user moves or deletes the file that they chose.
    pub file: PathBuf,
    /// The size over the size that covers the frame, in percent.
    pub zoom: u16,
    /// The move of the image, in points of the frame at its full size.
    pub x: i16,
    pub y: i16,
}

impl Picture {
    pub const ZOOM: std::ops::RangeInclusive<u16> = 100..=400;

    pub fn new(file: PathBuf) -> Self {
        Self { file, ..Self::default() }
    }
}

impl Default for Picture {
    fn default() -> Self {
        Self { file: PathBuf::new(), zoom: 100, x: 0, y: 0 }
    }
}

/// A drawing behind the name of the workspace, for the release.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Art {
    None,
    Waves,
    Contours,
    Dots,
}

impl Art {
    pub const ALL: [Self; 4] = [Self::None, Self::Waves, Self::Contours, Self::Dots];
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Repo {
    pub id: RepoId,
    pub name: String,
    pub path: PathBuf,
    /// `owner/name` on the forge, read from the `origin` remote.
    pub slug: Option<String>,
    /// The repository that holds this one as a submodule.
    pub parent: Option<RepoId>,
    /// The first commit. It stays when the folder moves, so the app finds the repository again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root: Option<String>,
}

/// Where a repository stands now. The engine reads it from Git and never stores it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RepoStatus {
    pub branch: Option<String>,
    pub default_branch: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub dirty: u32,
}
