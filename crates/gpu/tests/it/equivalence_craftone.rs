use lightcraft_develop::{DevelopSettings, Mask, MaskComponent, MaskOp, MaskShape};
use lightcraft_geom::Point;
use lightcraft_pipeline::{RenderRequest, SourceInfo};

use super::equivalence::{check, gpu, scene};

#[test]
fn mask_curves_and_exposure_zones_match_with_overlapping_masks() {
    if !gpu() {
        return;
    }
    let src = scene(0, 360, 240);
    let mut s = DevelopSettings::default();
    s.light.zone_shadows = 1.5;
    for id in 1..=3 {
        let mut m = Mask {
            id,
            components: vec![MaskComponent {
                name: None,
                op: MaskOp::Add,
                invert: false,
                shape: MaskShape::Linear { start: Point::new(0.1, 0.4), end: Point::new(0.9, 0.6) },
            }],
            ..Default::default()
        };
        m.adjust.amount = 175.;
        if id == 2 {
            m.adjust.zone_midtones = -1.9;
            m.adjust.curves = Some(
                lightcraft_develop::LocalCurves {
                    luma: vec![[0., 0.], [0.3, 0.45], [1., 1.]],
                    blue: vec![[0., 0.], [1., 0.92]],
                    ..Default::default()
                }
                .into(),
            );
        } else if id == 3 {
            m.adjust.curves = Some(lightcraft_develop::LocalCurves { green: vec![[0., 0.], [1., 0.9]], ..Default::default() }.into());
        }
        s.masks.push(m);
    }
    check("mask curves + zones", &src, &SourceInfo::default(), &s, &RenderRequest::fit(360, 240));
}
