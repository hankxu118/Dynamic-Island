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

fn pixels(art:&ColorImage)->Option<image::ImageBuffer<image::Rgba<u8>,&[u8]>> {
    let [w,h]=art.size;
    if w==0 || h==0 || w.checked_mul(h)?!=art.pixels.len(){return None;}
    image::ImageBuffer::from_raw(w.try_into().ok()?,h.try_into().ok()?,art.as_raw())
}

// The preferences and browser views need only a small, aspect-preserving image.
// Keep the original Arc on the CPU for artwork matching and full-DPI resampling.
pub(crate) fn preview(ctx:&egui::Context,art:&std::sync::Arc<ColorImage>)->TextureHandle {
    const MAX:u32=256;
    if let Some(src)=pixels(art) {
        let edge=src.width().max(src.height());
        if edge>MAX {
            let scale=|v:u32|((u64::from(v)*u64::from(MAX)+u64::from(edge/2))/u64::from(edge)).max(1) as u32;
            let (w,h)=(scale(src.width()),scale(src.height()));
            let small=imageops::thumbnail(&src,w,h);
            let filtered=ColorImage::from_rgba_premultiplied([w as usize,h as usize],small.as_raw());
            return ctx.load_texture("music-artwork",filtered,egui::TextureOptions::LINEAR);
        }
    }
    ctx.load_texture("music-artwork",art.clone(),egui::TextureOptions::LINEAR)
}

fn slot(large:bool)->egui::Id {egui::Id::new(("island-sized-art",large))}

pub(crate) fn release(ctx:&egui::Context) {
    ctx.data_mut(|data|{
        data.remove::<Sample>(slot(false));
        data.remove::<Sample>(slot(true));
    });
}

fn square(art:&ColorImage,target:usize)->Option<ColorImage> {
    let src=pixels(art)?;
    let [w,h]=art.size;
    let side=w.min(h);
    if target==0{return None;}
    let crop=imageops::crop_imm(&src,((w-side)/2) as u32,((h-side)/2) as u32,side as u32,side as u32);
    let n=target as u32;
    // Area average for strongly reduced icons. Keep premultiplied alpha
    // throughout to avoid bright fringes on translucent artwork.
    let pixels=if side>=target*3 {
        imageops::thumbnail(&*crop,n,n)
    }else{
        imageops::resize(&*crop,n,n,FilterType::CatmullRom)
    };
    Some(ColorImage::from_rgba_premultiplied([target,target],pixels.as_raw()))
}

pub(super) fn sized(ctx:&egui::Context,original:&ColorImage,handle:&TextureHandle,points:f32,large:bool)->(TextureId,egui::Rect) {
    let source=handle.id();
    let target=(points*ctx.pixels_per_point()).round().clamp(12.,512.) as usize;
    let key=slot(large);
    let full=egui::Rect::from_min_max(egui::Pos2::ZERO,egui::pos2(1.,1.));
    if let Some(cached)=ctx.data(|d|d.get_temp::<Sample>(key)){
        if cached.source==source && cached.target==target {return (cached.texture.id(),full);}
    }
    let [w,h]=original.size;
    if [target,target]==[w,h] && handle.size()==[w,h]{return (source,full);}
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
    fn preview_is_bounded_but_the_player_keeps_native_resolution() {
        let ctx=egui::Context::default();
        let art=std::sync::Arc::new(ColorImage::new([768,512],Color32::RED));
        let handle=preview(&ctx,&art);
        assert_eq!(handle.size(),[256,171]);
        assert_eq!(art.size,[768,512]);
        let square_art=std::sync::Arc::new(ColorImage::new([512,512],Color32::BLUE));
        let thumb=preview(&ctx,&square_art);
        let panel=sized(&ctx,&square_art,&thumb,512.,true).0;
        let icon=sized(&ctx,&square_art,&thumb,20.,false).0;
        assert_ne!(panel,thumb.id());
        assert_ne!(icon,panel);
        assert_eq!(ctx.data(|d|d.get_temp::<Sample>(slot(true))).unwrap().texture.size(),[512,512]);
        release(&ctx);
        assert!(ctx.data(|d|d.count::<Sample>()==0));
    }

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
