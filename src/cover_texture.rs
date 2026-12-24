//! A 768px texture drawn as a 20px sleeve with bilinear sampling reads
//! only four texels per fragment. Filter once at the actual device scale.
//! Keep two independent slots because both views are visible in the taskbar.
use eframe::egui::{self,ColorImage,TextureHandle,TextureId};
use image::imageops::{self,FilterType};

#[derive(Clone)]
struct Sample {
    source:TextureId,
    target:usize,
    texture:TextureHandle,
}

fn square(art:&ColorImage,target:usize)->Option<ColorImage> {
    let [w,h]=art.size;
    let side=w.min(h);
    if side==0 || target==0 || art.pixels.len()!=w.checked_mul(h)? {return None;}
    let (left,top)=((w-side)/2,(h-side)/2);
    let mut raw=Vec::with_capacity(side*side*4);
    for y in top..top+side {
        let start=y*w+left;
        for p in &art.pixels[start..start+side]{raw.extend_from_slice(&p.to_array());}
    }
    let src=image::RgbaImage::from_raw(side as u32,side as u32,raw)?;
    let n=target as u32;
    // Area average for strongly reduced icons. Keep premultiplied alpha
    // throughout to avoid bright fringes on translucent artwork.
    let pixels=if side>=target*3 {
        imageops::thumbnail(&src,n,n)
    }else{
        imageops::resize(&src,n,n,FilterType::CatmullRom)
    };
    Some(ColorImage::from_rgba_premultiplied([target,target],pixels.as_raw()))
}

pub(super) fn sized(ctx:&egui::Context,original:&ColorImage,handle:&TextureHandle,points:f32,large:bool)->(TextureId,egui::Rect) {
    let source=handle.id();
    let target=(points*ctx.pixels_per_point()).round().clamp(12.,512.) as usize;
    let key=egui::Id::new(("island-sized-art",large));
    let full=egui::Rect::from_min_max(egui::Pos2::ZERO,egui::pos2(1.,1.));
    if let Some(cached)=ctx.data(|d|d.get_temp::<Sample>(key)){
        if cached.source==source && cached.target==target {return (cached.texture.id(),full);}
    }
    let [w,h]=original.size;
    if [target,target]==[w,h]{return (source,full);}
    if let Some(filtered)=square(original,target) {
        let texture=ctx.load_texture("island-sleeve",filtered,egui::TextureOptions::LINEAR);
        let result=texture.id();
        ctx.data_mut(|d|d.insert_temp(key,Sample{source,target,texture}));
        return (result,full);
    }
    let edge=w.min(h) as f32;
    (source,egui::Rect::from_center_size(egui::pos2(0.5,0.5),egui::vec2(edge/w.max(1) as f32,edge/h.max(1) as f32)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Color32;
    #[test]
    fn artwork_resolves_high_frequency_detail_and_crops_the_center(){
        let mut source=ColorImage::new([500,400],Color32::RED);
        for y in 0..400 {for x in 50..450{
            source.pixels[y*500+x]=if (x+y)%2==0{Color32::BLACK}else{Color32::WHITE};
        }}
        let icon=square(&source,20).unwrap();
        assert!(icon.pixels.iter().all(|p|p.r()==p.g() && (125..=130).contains(&p.r())));
        let tiny=ColorImage::new([108,108],Color32::from_rgb(22,45,155));
        let big=square(&tiny,255).unwrap();
        assert_eq!(big.size,[255,255]);
        assert!(big.pixels.iter().all(|p|p.b().abs_diff(155)<=1));
    }
    #[test]
    fn artwork_cache_separates_thumbnail_and_panel_across_track_and_dpi_changes(){
        let ctx=egui::Context::default();
        let image=ColorImage::new([108,108],Color32::BLUE);
        let load=||ctx.load_texture("art",image.clone(),Default::default());
        let a=load();let b=load();
        let first=sized(&ctx,&image,&a,20.,false).0;
        let panel=sized(&ctx,&image,&a,170.,true).0;
        assert_ne!(panel,first);
        assert_eq!(first,sized(&ctx,&image,&a,20.,false).0);
        assert_ne!(first,sized(&ctx,&image,&b,20.,false).0);
        assert_ne!(panel,sized(&ctx,&image,&a,255.,true).0);
    }
}
