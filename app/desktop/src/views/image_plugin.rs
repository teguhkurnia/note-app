//! Renders Markdown images at their Marp-specified size in the preview.
//!
//! The built-in renderer ignores size specifiers in alt text, and its inline
//! image path measures each image at its max-content size, so a percentage width
//! cannot resolve against the column there. This plugin instead claims the whole
//! *paragraph* when it holds a single sized image and renders it as a block with
//! a definite width, which is where `50%` resolves correctly. Images without a
//! specifier, or images sharing a paragraph with text, fall through to the
//! built-in renderer unchanged.
//!
//! The plugin also resolves `assets/…` references (written by paste and drop) to
//! the data directory, since a plugin renders its own element and bypasses the
//! `image_source` resolver.

use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::component::text::{MarkdownNode, MarkdownParseContext, MarkdownPlugin, markdown_ast};
use gpui_kit::*;

use note_core::markdown::parse_image_size;

/// How a sized image's source resolves. Kept as plain data because
/// `MarkdownNode` requires `Send + Sync` and `ImageSource`'s custom-loader
/// variant is not thread-safe; the renderer converts this to an `ImageSource`.
#[derive(Clone)]
enum SizedImageSource {
    /// A local file, already resolved under the data root.
    File(std::path::PathBuf),
    /// A remote or data URL handed back to GPUI as-is.
    Url(String),
}

impl SizedImageSource {
    fn into_image_source(self) -> ImageSource {
        match self {
            SizedImageSource::File(path) => path.into(),
            SizedImageSource::Url(url) => ImageSource::from(url),
        }
    }
}

/// The typed data a sized-image block carries to its renderer.
struct SizedImage {
    src: SizedImageSource,
    width: Option<DefiniteLength>,
    height: Option<DefiniteLength>,
}

/// A [`MarkdownPlugin`] that sizes standalone images from `w:`/`h:` alt
/// specifiers and resolves `assets/…` sources to the data directory.
pub struct ImageSizePlugin {
    root: Arc<PathBuf>,
}

impl ImageSizePlugin {
    /// Builds the plugin for a data root; `assets/…` references resolve under it.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: Arc::new(root.into()),
        }
    }
}

impl MarkdownPlugin for ImageSizePlugin {
    fn name(&self) -> &str {
        "image-size"
    }

    // Block-level: a lone image paragraph becomes a full-width block, so a
    // percentage width resolves against the column instead of max-content.
    fn is_block(&self) -> bool {
        true
    }

    fn parse(
        &self,
        node: &markdown_ast::Node,
        _cx: &MarkdownParseContext<'_>,
    ) -> Option<MarkdownNode> {
        // Only a paragraph holding exactly one image is claimed; anything else
        // (prose, inline images, lists) stays with the built-in renderer.
        let markdown_ast::Node::Paragraph(paragraph) = node else {
            return None;
        };
        let [markdown_ast::Node::Image(image)] = paragraph.children.as_slice() else {
            return None;
        };

        let size = parse_image_size(&image.alt);
        if size.is_auto() {
            return None;
        }
        let width = size.width.as_deref().and_then(parse_length);
        let height = size.height.as_deref().and_then(parse_length);
        // A specifier we cannot turn into a length (bad unit) falls back to auto.
        if width.is_none() && height.is_none() {
            return None;
        }

        let label = if size.caption.is_empty() {
            "image".to_string()
        } else {
            size.caption.clone()
        };
        let data = SizedImage {
            src: resolve_image_source(&self.root, &image.url),
            width,
            height,
        };
        Some(
            MarkdownNode::new("image-size", data)
                .text(label)
                // Keep the source as the Markdown so copy/select round-trips.
                .markdown(format!("![{}]({})", image.alt, image.url)),
        )
    }

    fn render(&self, node: &MarkdownNode, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let Some(data) = node.data::<SizedImage>() else {
            return div().into_any_element();
        };

        // A definite-width block, so `w(relative(..))` on the image resolves
        // against the column. `max_w(relative(1.))` keeps a pixel width that is
        // wider than the column from overflowing.
        let mut image = img(data.src.clone().into_image_source())
            .object_fit(ObjectFit::Contain)
            .max_w(relative(1.));
        if let Some(width) = data.width {
            image = image.w(width);
        }
        if let Some(height) = data.height {
            image = image.h(height);
        }

        div()
            .w_full()
            .min_w_0()
            .flex()
            .justify_start()
            .child(image)
            .into_any_element()
    }
}

/// Turns a Marp size token into a GPUI length via the core parser.
///
/// `None` (an unsupported unit) makes the image fall back to its natural width.
fn parse_length(token: &str) -> Option<DefiniteLength> {
    match note_core::markdown::parse_image_length(token)? {
        note_core::markdown::ImageLength::Percent(fraction) => Some(relative(fraction)),
        note_core::markdown::ImageLength::Pixels(value) => Some(px(value).into()),
    }
}

/// Maps a Markdown image URL to a [`SizedImageSource`].
///
/// `assets/x.png` resolves under the data root; everything else stays a URL and
/// is handed to GPUI's loader, matching the built-in renderer's behavior.
fn resolve_image_source(root: &std::path::Path, url: &str) -> SizedImageSource {
    match note_core::assets::resolve_asset_at(root, url) {
        Some(path) => SizedImageSource::File(path),
        None => SizedImageSource::Url(url.to_string()),
    }
}
