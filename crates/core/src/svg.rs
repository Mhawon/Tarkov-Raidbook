//! Rendu des cartes SVG par tuiles : un seul étage du fichier, sur une zone donnée.

use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::{Options, Tree};

use crate::api::Error;
use crate::maps::Rect;

pub struct SvgLayer {
    tree: Tree,
    /// Zone couverte par le SVG, en coordonnées monde.
    rect: Rect,
}

/// Image RGBA, alpha prémultiplié.
pub struct Raster {
    pub size: usize,
    pub rgba: Vec<u8>,
}

impl SvgLayer {
    /// `group` : étage à garder ; `None` garde tout le fichier.
    pub fn new(svg: &str, group: Option<&str>, rect: Rect) -> Result<Self, Error> {
        let kept = match group {
            Some(group) => keep_group(svg, group)?,
            None => svg.to_owned(),
        };
        // L'ombre portée multiplie par mille le temps de rendu d'une tuile zoomée.
        let kept = kept.replace("filter:drop-shadow", "x-filter:drop-shadow");
        let tree =
            Tree::from_str(&kept, &Options::default()).map_err(|e| Error::Svg(e.to_string()))?;
        Ok(Self { tree, rect })
    }

    /// Dessine la zone carrée `area` (monde) dans une image de `size` pixels de côté.
    pub fn render(&self, area: Rect, size: u32) -> Option<Raster> {
        let mut pixmap = Pixmap::new(size, size)?;
        let (w, h) = (
            f64::from(self.tree.size().width()),
            f64::from(self.tree.size().height()),
        );
        // Équivalent de preserveAspectRatio="xMidYMid meet", le défaut du navigateur.
        let fit = (self.rect.width() / w).min(self.rect.height() / h);
        let center = self.rect.center();
        let left = center.x - w * fit / 2.0;
        let top = center.y - h * fit / 2.0;
        let zoom = f64::from(size) / area.width();
        let scale = (fit * zoom) as f32;
        let transform = Transform::from_row(
            scale,
            0.0,
            0.0,
            scale,
            ((left - area.min.x) * zoom) as f32,
            ((top - area.min.y) * zoom) as f32,
        );
        resvg::render(&self.tree, transform, &mut pixmap.as_mut());
        Some(Raster {
            size: size as usize,
            rgba: pixmap.take(),
        })
    }
}

/// Retire les étages (groupes `<g id>` à la racine) autres que `group` et ceux qui lui sont liés.
fn keep_group(svg: &str, group: &str) -> Result<String, Error> {
    let document = roxmltree::Document::parse(svg).map_err(|e| Error::Svg(e.to_string()))?;
    let mut out = String::with_capacity(svg.len());
    let mut from = 0;
    for node in document.root_element().children() {
        let removed = node.has_tag_name("g") || node.tag_name().name() == "g";
        let Some(id) = node.attribute("id").filter(|_| removed) else {
            continue;
        };
        if id == group || node.attribute("data-keep-with-group") == Some(group) {
            continue;
        }
        let range = node.range();
        out.push_str(&svg[from..range.start]);
        from = range.end;
    }
    out.push_str(&svg[from..]);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::maps::Point;

    const SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 20 10">
        <style>.a{fill:#ff0000}.b{fill:#0000ff}</style>
        <g id="Sol"><rect class="a" width="10" height="10"/></g>
        <g id="Etage"><rect class="b" x="10" width="10" height="10"/></g>
        <g id="Lie" data-keep-with-group="Sol"><rect class="b" width="2" height="2"/></g></svg>"##;

    fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Rect {
        Rect::from_corners(Point { x: x0, y: y0 }, Point { x: x1, y: y1 })
    }

    fn pixel(raster: &Raster, x: usize, y: usize) -> [u8; 4] {
        let i = (y * raster.size + x) * 4;
        raster.rgba[i..i + 4].try_into().unwrap()
    }

    #[test]
    fn keeps_only_the_requested_floor() {
        // Le SVG (2:1) est centré dans un carré monde de 20 : marge de 5 en haut et en bas.
        let square = rect(0.0, 0.0, 20.0, 20.0);
        let ground = SvgLayer::new(SVG, Some("Sol"), square).unwrap();
        let raster = ground.render(square, 20).unwrap();
        assert_eq!(pixel(&raster, 5, 2), [0; 4]);
        assert_eq!(pixel(&raster, 5, 10), [255, 0, 0, 255]);
        assert_eq!(pixel(&raster, 0, 5), [0, 0, 255, 255]);
        assert_eq!(pixel(&raster, 15, 10), [0; 4]);
        let floor = SvgLayer::new(SVG, Some("Etage"), square).unwrap();
        let raster = floor.render(rect(10.0, 5.0, 20.0, 15.0), 10).unwrap();
        assert_eq!(pixel(&raster, 5, 5), [0, 0, 255, 255]);
    }

    #[test]
    fn invalid_svg_is_an_error() {
        assert!(SvgLayer::new("<svg", Some("Sol"), Rect::default()).is_err());
    }
}
