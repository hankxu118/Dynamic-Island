use super::*;

// 同名文字也可能出现在侧栏和页面标题里，只取顶部卡片中与开关对齐的那一行。
fn feature_header_switch(h:&H,label:&str)->Rect {
    let toggle=page_management_text_rects(h,label)
        .filter(|title|title.left()>180.0 && title.top()<220.0)
        .find_map(|title|h.shapes.iter().find_map(|shape|match &shape.shape {
            egui::Shape::Rect(r) if r.rect.size()==egui::vec2(34.0,20.0)
                && r.rect.left()>title.right() && r.rect.center().y>title.top()
                && r.rect.center().y<title.bottom()+24.0 && shape.clip_rect.contains_rect(r.rect)=>Some(r.rect),
            _=>None,
        })).unwrap_or_else(||panic!("找不到「{label}」顶部开关"));
    for old in ["开启","已开启","已关闭"] {
        assert!(!page_management_text_rects(h,old).any(|r|(r.center().y-toggle.center().y).abs()<10.0),
            "「{label}」顶部开关应替代旧的「{old}」");
    }
    toggle
}

#[test]
fn feature_header_switches_keep_settings_accessible_and_toggle_independently() {
    use crate::app::{OFFICE_PAGE,PAGE_NAMES,PAGE_SETTINGS_TABS};
    let _guard=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=H::new();
    for page in 0..PAGE_NAMES.len() {h.app.set_page_visible(page,page!=OFFICE_PAGE);}
    h.app.open_settings();
    h.ctx.set_embed_viewports(false);
    let enabled=h.app.settings.visible_pages;
    for (page,tab) in PAGE_SETTINGS_TABS.into_iter().enumerate() {
        if page==OFFICE_PAGE {continue;}
        let label=PAGE_NAMES[page];
        h.app.show_page(page);
        h.app.settings_tab=tab;
        for _ in 0..3 {draw_page_management(&mut h,vec![]);}
        let toggle=feature_header_switch(&h,label);
        click_page_management(&mut h,toggle.center());
        let mut disabled=enabled;
        disabled[page]=false;
        assert_eq!(h.app.settings.visible_pages,disabled,"只关闭「{label}」");
        assert_ne!(h.app.page(),page,"关闭当前页后应切走");
        assert!(h.app.settings_open);
        let saved=crate::model::Settings::load();
        assert_eq!(saved.visible_pages,disabled);
        assert!(!saved.hidden_settings_pages[page]);

        // 从通用页点回该功能，合并页内的两个开关也要各自可恢复。
        h.app.settings_tab=0;
        for _ in 0..2 {draw_page_management(&mut h,vec![]);}
        let group=crate::extras::settings_tab_group_for_tests(tab);
        let entry=page_management_text_rects(&h,group).find(|r|r.right()<180.0)
            .unwrap_or_else(||panic!("关闭「{label}」后应保留侧栏入口"));
        click_page_management(&mut h,entry.center());
        for _ in 0..2 {draw_page_management(&mut h,vec![]);}
        let toggle=feature_header_switch(&h,label);
        let open=page_management_text_rects(&h,"打开")
            .find(|r|r.right()<toggle.left() && (r.center().y-toggle.center().y).abs()<10.0)
            .expect("关闭后应保留同一行的打开按钮");
        click_page_management(&mut h,open.center());
        assert!(h.app.settings_open && !h.app.module_on(page),"已关闭的页面不能直接打开");
        click_page_management(&mut h,toggle.center());
        assert_eq!(h.app.settings.visible_pages,enabled,"重新开启「{label}」");
        assert_eq!(crate::model::Settings::load().visible_pages,enabled);
    }
}

#[test]
fn feature_header_protects_the_last_page_and_alerts_stay_independent() {
    use crate::app::{MUSIC_PAGE,PAGE_SETTINGS_TABS};
    let _guard=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=H::new();
    h.app.settings.visible_pages.fill(false);
    h.app.set_page_visible(MUSIC_PAGE,true);
    h.app.settings_tab=PAGE_SETTINGS_TABS[MUSIC_PAGE];
    h.app.open_settings();
    h.ctx.set_embed_viewports(false);
    for _ in 0..3 {draw_page_management(&mut h,vec![]);}
    let toggle=feature_header_switch(&h,"音乐");
    click_page_management(&mut h,toggle.center());
    assert!(h.app.module_on(MUSIC_PAGE),"至少保留一页");

    let pages=h.app.settings.visible_pages;
    h.app.settings_tab=6;
    h.app.settings.notifications=true;
    for expected in [false,true] {
        for _ in 0..2 {draw_page_management(&mut h,vec![]);}
        let toggle=feature_header_switch(&h,"消息提醒");
        assert!(!page_management_text_rects(&h,"打开").any(|r|(r.center().y-toggle.center().y).abs()<10.0));
        click_page_management(&mut h,toggle.center());
        assert_eq!(h.app.settings.notifications,expected);
        let saved=crate::model::Settings::load();
        assert_eq!(saved.notifications,expected);
        assert_eq!(saved.visible_pages,pages);
    }
}

#[test]
fn time_island_settings_follow_page_order_and_toggle_independently() {
    use crate::app::{TIME_ISLAND_PAGE, WEATHER_PAGE, PAGE_SETTINGS_TABS};
    use crate::extras::{SETTINGS_TAB_PAGES, SETTINGS_TAB_TIME_ISLAND};
    let _guard=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=H::new();
    h.app.settings_tab=SETTINGS_TAB_PAGES;
    h.app.set_page_visible(TIME_ISLAND_PAGE,true);
    h.app.set_page_visible(WEATHER_PAGE,false);
    let slot=h.app.settings.page_order.iter().position(|&p|p==TIME_ISLAND_PAGE).unwrap();
    h.app.settings.page_order[..=slot].rotate_right(1);
    h.app.open_settings();
    h.ctx.set_embed_viewports(false);
    for _ in 0..3 {draw_page_management(&mut h,vec![]);}
    let sidebar=|h:&H,label:&str|page_management_text_rects(h,label).find(|r|r.right()<180.0).unwrap();
    assert!(sidebar(&h,"时光岛").top()<sidebar(&h,"音乐").top());
    assert!(page_management_row_title(&h,"时光岛",true).top()<page_management_row_title(&h,"音乐",true).top());
    let switch=page_management_switch(&h,"时光岛",true).0.center();
    click_page_management(&mut h,switch);
    assert!(!h.app.module_on(TIME_ISLAND_PAGE));
    draw_page_management(&mut h,vec![]);
    let jump=page_management_text_rects(&h,"设置 ›").find(|r|(r.center().y-switch.y).abs()<10.0).unwrap();
    click_page_management(&mut h,jump.center());
    assert_eq!(h.app.settings_tab,SETTINGS_TAB_TIME_ISLAND);
    assert_eq!(PAGE_SETTINGS_TABS[TIME_ISLAND_PAGE],SETTINGS_TAB_TIME_ISLAND);
    for _ in 0..2 {draw_page_management(&mut h,vec![]);}
    let enable=feature_header_switch(&h,"时光岛");
    click_page_management(&mut h,enable.center());
    assert!(h.app.module_on(TIME_ISLAND_PAGE) && !h.app.module_on(WEATHER_PAGE));
    for _ in 0..2 {draw_page_management(&mut h,vec![]);}
    let open=page_management_text_rects(&h,"打开").next().unwrap();
    click_page_management(&mut h,open.center());
    assert_eq!(h.app.page(),TIME_ISLAND_PAGE);
    assert!(!h.app.settings_open);
}

#[test]
fn time_island_shortcut_can_change_or_hide_without_enabling_a_page() {
    use crate::app::{FOCUS_PAGE, MUSIC_PAGE, TIME_ISLAND_PAGE, TODO_PAGE};
    let _guard=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=H::new();
    h.app.settings_tab=crate::extras::SETTINGS_TAB_TIME_ISLAND;
    for page in [TIME_ISLAND_PAGE,MUSIC_PAGE,TODO_PAGE] {h.app.set_page_visible(page,true);}
    h.app.settings.time_island_shortcut=Some(FOCUS_PAGE);
    h.app.set_page_visible(FOCUS_PAGE,false);
    h.app.open_settings();
    h.ctx.set_embed_viewports(false);
    for (current,choice,expected) in [("专注（已关闭）","音乐",Some(MUSIC_PAGE)),("音乐","隐藏",None)] {
        for _ in 0..3 {draw_page_management(&mut h,vec![]);}
        let row=page_management_text_rects(&h,"快捷入口").next().unwrap();
        let button=page_management_text_rects(&h,current).find(|r|r.left()>row.right()).unwrap();
        click_page_management(&mut h,button.center());
        for _ in 0..2 {draw_page_management(&mut h,vec![]);}
        let option=|label:&str|page_management_text_rects(&h,label)
            .find(|r|r.left()>row.right() && r.center().y>row.bottom());
        for excluded in ["专注","待办","时光岛"] {assert!(option(excluded).is_none());}
        let target=option(choice).unwrap();
        click_page_management(&mut h,target.center());
        assert_eq!(h.app.settings.time_island_shortcut,expected);
        assert_eq!(crate::model::Settings::load().time_island_shortcut,expected);
        assert!(!h.app.module_on(FOCUS_PAGE));
    }
}

#[test]
fn disabled_module_settings_dismiss_existing_popups_and_allow_reenabling() {
    use crate::app::{CALENDAR_PAGE, MAIL_PAGE, PAGE_SETTINGS_TABS, WEATHER_PAGE};
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    for page in [MAIL_PAGE,CALENDAR_PAGE,WEATHER_PAGE] {
        let mut h=H::new();
        h.app.set_page_visible(page,false);
        h.app.settings_tab=PAGE_SETTINGS_TABS[page];
        h.app.open_settings();
        h.ctx.set_embed_viewports(false);
        match page {
            MAIL_PAGE=>h.app.mail.form.open=true,
            CALENDAR_PAGE=>h.app.calendar.form.open=true,
            WEATHER_PAGE=>h.app.weather_source.tutorial_open=true,
            _=>unreachable!(),
        }

        for _ in 0..3 {draw_page_management(&mut h,vec![]);}
        assert!(!h.app.mail.form.open && !h.app.calendar.form.open
            && !h.app.weather_source.tutorial_open,
            "关闭的模块应收起旧设置弹窗：{page}");
        let enable=feature_header_switch(&h,crate::app::PAGE_NAMES[page]);
        click_page_management(&mut h,enable.center());
        assert!(h.app.module_on(page),"独立设置页应可重新启用模块：{page}");
        assert!(crate::model::Settings::load().visible_pages[page]);
    }
}
