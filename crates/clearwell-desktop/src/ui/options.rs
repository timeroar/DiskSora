use super::*;
use component::checkbox::Checkbox;
mod filters;
use component::input::{InputState, Textarea, TextareaState};
use dupclean_engine::selection::{self, CustomSelectRule};
use serde_json::Value;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Section {
    Tool(ToolKind),
    Filters,
    General,
    Select,
    Preset(Option<usize>),
}

pub(crate) struct Editor {
    pub(super) section: Section,
    fields: Vec<Field>,
    preset_tools: bool,
    use_current: bool,
    error: String,
}
struct Field {
    key: &'static str,
    title: String,
    choices: Vec<&'static str>,
    value: Value,
    input: Option<Entity<InputState>>,
    area: Option<Entity<TextareaState>>,
}

impl Editor {
    pub(super) fn height(&self, scale: f32) -> f32 {
        let content = if self.section == Section::Tool(DiskUsage) {
            336.
        } else if matches!(self.section, Section::Preset(_)) {
            528.
        } else if self.section == Section::Filters {
            let mut height = 384.;
            if self.fields.iter().any(|f| f.key == "reference") {
                height += 38.;
            }
            if !self.fields.iter().any(|f| f.key == "min_size") {
                height -= 58.;
            }
            height
        } else {
            self.fields
                .iter()
                .map(|f| {
                    if f.area.is_some() {
                        99.
                    } else if f.value.is_boolean() {
                        36.
                    } else {
                        54.
                    }
                })
                .sum::<f32>()
        };
        (110. + content * scale.max(1.)).clamp(178., 690.)
    }
}
impl Section {
    fn title(self) -> String {
        match self {
            Self::Tool(DiskUsage) => t("disk.options"),
            Self::Tool(k) => title(k),
            Self::Filters => t("btn.filters"),
            Self::Select => t("btn.custom_select"),
            Self::General => t("dash.advanced"),
            Self::Preset(None) => t("prefs.new"),
            Self::Preset(Some(_)) => t("prefs.edit_preset"),
        }
    }
    fn has_filters(self) -> bool {
        matches!(self, Self::Filters | Self::Preset(_))
    }
    fn fields(self) -> impl Iterator<Item = &'static str> {
        let extra = if matches!(self, Self::Preset(_)) {
            [
                Self::Filters.schema(),
                Self::Tool(Duplicates).schema(),
                Self::Tool(BigFiles).schema(),
            ]
        } else {
            ["", "", ""]
        };
        std::iter::once(self.schema())
            .chain(extra)
            .flat_map(str::split_whitespace)
    }
    fn schema(self) -> &'static str {
        match self {
            Self::Filters => {
                "included:label.scan_location excluded:label.exclude reference:label.reference recursive:label.recursive excluded_globs:filter.pattern allowed_extensions:label.allow_ext excluded_extensions:label.deny_ext min_size:filter.min max_size:filter.max"
            }
            Self::Select => {
                "name_contains:label.cs_name path_contains:label.cs_path extension:label.cs_ext min_size:filter.min max_size:filter.max keep_one_per_group:label.cs_keep_one"
            }
            Self::General => {
                "ui_scale:label.scale remember_window_size:label.remember_win toolbar_icons_only:label.icons_only col_name_width:prefs.name_width col_meta_width:prefs.meta_width thread_number:label.threads hide_hard_links:label.hide_hl use_cache:label.cache_enable play_sound_on_complete:label.sound notify_on_complete:label.notify"
            }
            Self::Preset(_) => "name:prefs.preset_name",
            Self::Tool(k) => match k {
                Duplicates => {
                    "duplicate/method:label.dup_method:Hash,Name,Size,SizeAndName duplicate/hash_algo:label.dup_hash:Blake3,Xxh3,Crc32 duplicate/case_sensitive_name:label.name_case"
                }
                BigFiles => "big_mode:opt.mode:Biggest,Smallest big_count:opt.count",
                Temporary => "temp_suffixes:opt.temp_suffix",
                EmptyFiles => {
                    "empty_files/all_zeros:opt.empty_zeros empty_files/only_nonprintable:opt.empty_nonprint"
                }
                BadNames => {
                    "bad_names/uppercase_ext:opt.uppercase_ext bad_names/emoji:opt.emoji bad_names/trailing_spaces:opt.space_trim bad_names/non_ascii:opt.non_ascii bad_names/restricted_chars:opt.forbidden_chars bad_names/repeated_chars:opt.repeat_chars"
                }
                SimilarImages => {
                    "similar_images/max_difference:opt.max_diff similar_images/hash_size:opt.hash_side:8,16,32,64 similar_images/hash_alg:opt.algorithm:Mean,Gradient,Blockhash,DoubleGradient,VertGradient,Median similar_images/image_filter:opt.filter:Lanczos3,Nearest,Triangle,CatmullRom,Gaussian similar_images/geometric:opt.geom:Off,MirrorFlip,MirrorFlipRotate90 similar_images/exclude_same_size:opt.ignore_same_size similar_images/exclude_same_resolution:opt.ignore_same_res"
                }
                SimilarVideos => {
                    "similar_videos/preset:opt.preset:NearIdentical,Similar,Movies,Custom similar_videos/audio_mode:opt.audio_mode similar_videos/tolerance:opt.max_diff similar_videos/exclude_same_size:opt.ignore_same_size similar_videos/exclude_same_resolution:opt.ignore_same_res similar_videos/skip_forward_amount:opt.skip_intro similar_videos/window_duration:opt.window_dur similar_videos/crop_detect:opt.letterbox similar_videos/window_count:opt.window_count similar_videos/duration_tolerance_pct:opt.duration_tol similar_videos/min_matching_windows:opt.min_match similar_videos/subclip_min_match:opt.sub_tol similar_videos/generate_thumbnails:opt.thumbnails similar_videos/audio_similarity_percent:opt.fp_threshold similar_videos/audio_maximum_difference:opt.max_diff similar_videos/audio_length_ratio:opt.duration_tol similar_videos/audio_min_duration_seconds:opt.min_segment"
                }
                SameMusic => {
                    "same_music/use_fingerprint:opt.fingerprint same_music/tag_title:opt.music_title same_music/tag_artist:opt.music_artist same_music/tag_year:opt.music_year same_music/tag_bitrate:opt.music_bitrate same_music/tag_genre:opt.music_genre same_music/tag_length:opt.music_length same_music/approximate_comparison:opt.approx_compare same_music/maximum_difference:opt.max_diff same_music/minimum_segment_duration:opt.min_segment same_music/filter_by_similar_titles:tool.same_music"
                }
                BrokenFiles => {
                    "broken_files/image:opt.broken_image broken_files/audio:opt.broken_audio broken_files/pdf:opt.broken_pdf broken_files/archive:opt.broken_archive broken_files/font:opt.broken_font broken_files/markup:opt.broken_markup broken_files/video_ffprobe:opt.broken_video_ffprobe broken_files/video_ffmpeg:opt.broken_video_ffmpeg"
                }
                ExifRemover => "exif/ignored_tags:opt.ignore_tags exif/overwrite:opt.override_file",
                VideoOptimizer => {
                    "video_optimizer/crop_mode:opt.crop_mode video_optimizer/excluded_codecs:opt.exclude_codecs video_optimizer/overwrite:opt.override_file video_optimizer/generate_thumbnails:opt.thumbnails video_optimizer/crf:CRF video_optimizer/hardware_encoder:opt.hw_accel:None,Nvenc,Vaapi,Qsv,VideoToolbox,Amf video_optimizer/noise_reduction:opt.noise:None,Hqdn3d video_optimizer/noise_reduction_strength:opt.noise video_optimizer/fail_if_not_smaller:opt.fail_if_larger video_optimizer/limit_video_size:opt.limit_res video_optimizer/max_width:opt.max_w video_optimizer/max_height:opt.max_h video_optimizer/max_fps:opt.max_fps video_optimizer/custom_ffmpeg_command:opt.custom_ffmpeg video_optimizer/codec:opt.codec:H264,H265,Av1,Vp9"
                }
                DiskUsage => {
                    "disk_usage/sunburst_levels:opt.sunburst_levels:2,3,4,5,6,7,8 disk_usage/detail_group_exp:disk.threshold:2,3,4,5,6,7 disk_usage/type_detect_mode:opt.type_detect:0,1,2 disk_usage/type_folder:opt.type_folder disk_usage/type_audio:opt.type_audio disk_usage/type_video:opt.type_video disk_usage/type_image:opt.type_image disk_usage/type_archive:opt.type_archive disk_usage/type_document:opt.type_doc disk_usage/type_code:opt.type_code disk_usage/type_disk_image:opt.type_diskimg disk_usage/type_binary:opt.type_bin disk_usage/type_other:opt.type_other"
                }
                EmptyFolders | BadExtensions | InvalidSymlinks => Self::Filters.schema(),
            },
        }
    }
}
fn display(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        Value::Array(a) => a.iter().map(display).collect::<Vec<_>>().join("\n"),
        _ => v.to_string(),
    }
}
fn parse(original: &Value, text: &str, optional: bool) -> anyhow::Result<Value> {
    let s = text.trim();
    if optional && s.is_empty() {
        return Ok(Value::Null);
    }
    Ok(match original {
        Value::Array(_) => Value::Array(
            s.lines()
                .map(str::trim)
                .filter(|x| !x.is_empty())
                .map(Value::from)
                .collect(),
        ),
        Value::Number(_) | Value::Null => Value::Number(s.parse()?),
        _ => Value::from(s),
    })
}
fn validate_preset(p: &Preset, saved: &[Preset], index: Option<usize>) -> anyhow::Result<()> {
    anyhow::ensure!(!p.name.trim().is_empty(), "{}", t("prefs.need_name"));
    anyhow::ensure!(
        !p.included.is_empty() && p.included.iter().all(|path| !path.as_os_str().is_empty()),
        "{}",
        t("prefs.need_path")
    );
    anyhow::ensure!(p.min_size <= p.max_size, "{}", t("filter.range"));
    anyhow::ensure!(p.big_count > 0, "{}", t("prefs.need_count"));
    let duplicate = saved
        .iter()
        .enumerate()
        .any(|(i, old)| Some(i) != index && old.name.trim().eq_ignore_ascii_case(p.name.trim()));
    anyhow::ensure!(!duplicate, "{}", t("prefs.name_taken"));
    Ok(())
}

impl Desktop {
    pub(in crate::ui) fn active_preset(&self) -> Option<usize> {
        self.config.presets.iter().position(|p| {
            p.name == self.preset.name
                && serde_json::to_value(p).ok() == serde_json::to_value(&self.preset).ok()
        })
    }
    pub(in crate::ui) fn activate_preset(&mut self, p: Preset) {
        self.preset.name.clone_from(&p.name);
        if serde_json::to_value(&self.preset).ok() != serde_json::to_value(&p).ok() {
            self.reset();
        }
        self.preset = p;
        self.status = if self.preset.name.is_empty() {
            t("label.scan_location")
        } else {
            self.preset.name.clone()
        };
    }
    pub(crate) fn edit(&mut self, section: Section, window: &mut Window, cx: &mut Context<Self>) {
        if self.running() {
            return;
        }
        let section = match section {
            Section::Tool(EmptyFolders | BadExtensions | InvalidSymlinks) => Section::Filters,
            other => other,
        };
        let mut source = self.source(section);
        if section == Section::Preset(None) {
            source["name"] = Value::String(String::new());
        }
        self.open_editor(section, source, false, window, cx);
    }
    fn open_editor(
        &mut self,
        section: Section,
        source: Value,
        use_current: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tool = self.current().unwrap_or(Duplicates);
        let fields = section
            .fields()
            .filter(|spec| {
                section != Section::Filters
                    || filters::visible(tool, spec.split(':').next().unwrap())
            })
            .map(|spec| {
                let mut split = spec.split(':');
                let key = split.next().unwrap();
                let label = split.next().unwrap();
                let title = match label {
                    "CRF" => label.to_owned(),
                    _ if key.starts_with("similar_videos/audio_") => {
                        format!("Audio · {}", t(label))
                    }
                    _ => t(label),
                };
                let choices: Vec<_> = split
                    .next()
                    .map(|v| v.split(',').collect())
                    .unwrap_or_default();
                let value = source.pointer(&format!("/{key}")).unwrap().clone();
                let area = (value.is_array() && !section.has_filters()).then(|| {
                    cx.new(|cx| {
                        TextareaState::new(window, cx)
                            .rows(3)
                            .default_value(display(&value))
                    })
                });
                let input =
                    (area.is_none() && !value.is_boolean() && choices.is_empty()).then(|| {
                        cx.new(|cx| {
                            InputState::new(window, cx)
                                .placeholder(filters::hint(key, section))
                                .default_value(filters::input_text(key, &value, section))
                        })
                    });
                Field {
                    key,
                    title,
                    choices,
                    value,
                    input,
                    area,
                }
            })
            .collect();
        #[cfg(debug_assertions)]
        let tools_tab = flag("--portable") && flag("--ui-preset-tools");
        #[cfg(not(debug_assertions))]
        let tools_tab = false;
        self.sheet = Some(Sheet::Edit(Editor {
            section,
            fields,
            preset_tools: tools_tab && matches!(section, Section::Preset(_)),
            use_current,
            error: String::new(),
        }));
        cx.notify()
    }
    #[cfg(debug_assertions)]
    pub(in crate::ui) fn test_preset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        assert!(self.config.presets.is_empty() && self.page == Page::Settings);
        let set = |this: &mut Self,
                   key: &str,
                   value: &str,
                   window: &mut Window,
                   cx: &mut Context<Self>| {
            let Some(Sheet::Edit(e)) = &this.sheet else {
                panic!()
            };
            let f = e.fields.iter().find(|f| f.key == key).unwrap();
            f.input
                .as_ref()
                .unwrap()
                .update(cx, |s, cx| s.set_value(value.to_owned(), window, cx));
        };
        set(self, "name", "Downloads", window, cx);
        assert!(self.apply_editor(cx).is_err());
        set(self, "included", r"C:\Downloads; D:\Video", window, cx);
        set(self, "excluded", r"C:\Downloads\Cache", window, cx);
        set(self, "allowed_extensions", "mp4; mkv", window, cx);
        set(self, "min_size", "1.5 GB", window, cx);
        set(self, "big_count", "25", window, cx);
        self.apply_editor(cx).unwrap();
        assert_eq!(self.preset.included.len(), 2);
        assert_eq!(self.preset.min_size, 1536 * 1024 * 1024);
        assert_eq!(self.preset.big_count, 25);
        assert!(self.job.is_none());
        self.preset = Preset::default();
        self.edit(Section::Preset(Some(0)), window, cx);
        set(self, "name", "Video", window, cx);
        self.apply_editor(cx).unwrap();
        assert!(self.preset.included.is_empty());
        let (cfg, _) = crate::preferences::load(self.config.portable_root.clone());
        assert_eq!(cfg.presets.len(), 1);
        assert_eq!(cfg.presets[0].name, "Video");
        assert_eq!(cfg.presets[0].allowed_extensions.len(), 2);
        assert_eq!(cfg.presets[0].excluded.len(), 1);
        assert_eq!(cfg.presets[0].big_count, 25);
        eprintln!("preset create edit reload verified");
    }

    fn source(&self, section: Section) -> Value {
        match section {
            Section::General => serde_json::to_value(&self.config),
            Section::Select => serde_json::to_value(&self.config.custom_select),
            Section::Preset(Some(i)) => serde_json::to_value(&self.config.presets[i]),
            _ => serde_json::to_value(&self.preset),
        }
        .unwrap()
    }
    fn apply_editor(&mut self, cx: &mut Context<Self>) -> anyhow::Result<()> {
        let Some(Sheet::Edit(editor)) = &self.sheet else {
            return Ok(());
        };
        let section = editor.section;
        let mut source = if editor.use_current {
            serde_json::to_value(&self.preset)?
        } else {
            self.source(section)
        };
        for f in &editor.fields {
            *source.pointer_mut(&format!("/{}", f.key)).unwrap() = if let Some(input) = &f.input {
                filters::read_input(f, &input.read(cx).value(), section)
                    .map_err(|_| anyhow::anyhow!("{} · {}", f.title, t("menu.invalid")))?
            } else if let Some(area) = &f.area {
                parse(&f.value, &area.read(cx).value(), false)?
            } else {
                f.value.clone()
            };
        }
        match section {
            Section::General => {
                let mut cfg: AppConfig = serde_json::from_value(source)?;
                cfg.ui_scale = cfg.ui_scale.clamp(0.75, 1.6);
                cfg.col_name_width = cfg.col_name_width.clamp(140., 900.);
                cfg.col_meta_width = cfg.col_meta_width.clamp(56., 360.);
                cfg.thread_number = cfg.thread_number.min(256);
                if cfg.hide_hard_links != self.config.hide_hard_links {
                    self.reset()
                }
                self.config = cfg;
            }
            Section::Select => {
                let rule: CustomSelectRule = serde_json::from_value(source)?;
                anyhow::ensure!(
                    rule.min_size.unwrap_or_default() <= rule.max_size.unwrap_or(u64::MAX),
                    "{}",
                    t("menu.invalid")
                );
                if let Some(r) = self.current().and_then(|k| self.results.get_mut(&k)) {
                    let mut flags = vec![false; r.files];
                    match r.data.as_deref() {
                        Some(ToolResult::Flat { items, .. }) => {
                            selection::apply_custom_select_flat(items, &mut flags, &rule)
                        }
                        Some(ToolResult::Duplicates { groups, .. }) => {
                            selection::apply_custom_select_groups(groups, &mut flags, &rule)
                        }
                        _ => return Ok(()),
                    }
                    r.clear();
                    let mut flags = flags.into_iter();
                    for i in 0..r.rows.len() {
                        if r.entry(i).is_some() && flags.next() == Some(true) {
                            r.toggle(i)
                        }
                    }
                }
                self.config.custom_select = rule;
            }
            Section::Preset(index) => {
                let mut p: Preset = serde_json::from_value(source)?;
                p.name = p.name.trim().to_owned();
                validate_preset(&p, &self.config.presets, index)?;
                let saved = format!("{} · {}", t("prefs.saved_ok"), p.name);
                let apply = index.is_none() || editor.use_current || index == self.active_preset();
                let mut config = self.config.clone();
                if let Some(i) = index {
                    config.presets[i] = p.clone();
                } else {
                    config.presets.push(p.clone());
                }
                crate::preferences::save(&config, self.dark)?;
                self.config = config;
                if apply {
                    self.activate_preset(p);
                }
                self.status = saved;
            }
            _ => {
                let p: Preset = serde_json::from_value(source)?;
                anyhow::ensure!(p.min_size <= p.max_size, "{}", t("filter.range"));
                anyhow::ensure!(
                    p.big_count > 0
                        && p.similar_videos.window_count > 0
                        && p.similar_videos.window_duration > 0
                        && p.video_optimizer.crf <= 63,
                    "{}",
                    t("menu.invalid")
                );
                let changed = serde_json::to_value(&self.preset)? != serde_json::to_value(&p)?;
                if changed
                    && section == Section::Tool(DiskUsage)
                    && self.disk.is_some()
                    && p.disk_usage.type_detect_mode == self.preset.disk_usage.type_detect_mode
                {
                    let opts = p.disk_usage.clone();
                    let mut tree = self.disk.as_ref().unwrap().tree.unfiltered();
                    self.run(cx, move || {
                        tree.apply_types(&opts);
                        Ok(operations::Outcome::Disk(Box::new(Disk::with_options(
                            tree, &opts,
                        ))))
                    });
                } else if changed {
                    self.reset()
                }
                self.preset = p;
            }
        }
        self.sheet = None;
        if matches!(section, Section::General | Section::Select) {
            self.save(cx)
        }
        cx.notify();
        Ok(())
    }
    fn field_check(i: usize, f: &Field, cx: &Context<Self>) -> Checkbox {
        Checkbox::new(("flag", i))
            .checked(f.value.as_bool().unwrap())
            .label(f.title.clone())
            .on_click(cx.listener(move |this, value: &bool, _, cx| {
                if let Some(Sheet::Edit(e)) = &mut this.sheet {
                    e.fields[i].value = Value::Bool(*value);
                    cx.notify()
                }
            }))
    }

    pub(super) fn editor(&self, editor: &Editor, c: Colors, cx: &Context<Self>) -> AnyElement {
        let mut body = col()
            .id(("options", editor.preset_tools as usize))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px_4();
        let compact = editor.section.has_filters();
        let disk = editor.section == Section::Tool(DiskUsage);
        let can_scan = editor.section == Section::Filters && self.current().is_some();
        let heading = |key: &str| {
            row()
                .flex_none()
                .pt_2()
                .pb_1()
                .text_size(px(13.))
                .text_color(c.accent)
                .font_weight(FontWeight::SEMIBOLD)
                .child(t(key))
                .child(div().flex_1().h(px(1.)).bg(c.border))
        };
        let shared = can_scan && self.current().is_some_and(ToolKind::is_free_space);
        if let Section::Preset(index) = editor.section {
            body = body.child(
                div()
                    .flex_none()
                    .pt_2()
                    .pb_1()
                    .text_size(px(13.))
                    .text_color(c.muted)
                    .child(t(if index.is_some() && !editor.use_current {
                        "prefs.modify_hint"
                    } else {
                        "prefs.create_hint"
                    })),
            );
        }
        for (i, f) in editor.fields.iter().enumerate() {
            if matches!(editor.section, Section::Preset(_)) && f.key != "name" {
                let tool = f.key.starts_with("duplicate/") || f.key.starts_with("big_");
                if tool != editor.preset_tools {
                    continue;
                }
            }
            if editor.section == Section::General {
                match f.key {
                    "ui_scale" => body = body.child(heading("prefs.layout")),
                    "thread_number" => body = body.child(heading("prefs.scan")),
                    "play_sound_on_complete" => body = body.child(heading("prefs.complete")),
                    _ => (),
                }
            }
            if disk {
                match f.key {
                    "disk_usage/sunburst_levels" => body = body.child(heading("disk.chart")),
                    "disk_usage/type_detect_mode" => body = body.child(heading("disk.detect")),
                    _ if f.value.is_boolean() => continue,
                    _ => (),
                }
            }
            if compact && matches!(f.key, "included" | "excluded_globs" | "allowed_extensions") {
                let label = match f.key {
                    "included" => "filter.paths",
                    "excluded_globs" => "filter.skip",
                    _ if shared => "filter.big",
                    _ => "filter.files",
                };
                body = body.child(heading(label));
            }
            if compact && f.key == "duplicate/method" {
                body = body.child(heading("tool.duplicates"));
            }
            if compact && f.key == "big_mode" {
                body = body.child(heading("tool.big_files"));
            }
            if compact && f.key == "max_size" {
                continue;
            }
            if compact && f.key == "recursive" {
                body = body.child(
                    row()
                        .flex_none()
                        .py_1()
                        .child(div().w(px(120.)))
                        .child(
                            component::checkbox::Checkbox::new("recurse")
                                .checked(f.value.as_bool().unwrap())
                                .label(t("filter.recursive"))
                                .on_click(cx.listener(move |this, value: &bool, _, cx| {
                                    if let Some(Sheet::Edit(e)) = &mut this.sheet {
                                        e.fields[i].value = Value::Bool(*value);
                                        cx.notify();
                                    }
                                })),
                        )
                        .child(
                            grow()
                                .text_right()
                                .text_color(c.muted)
                                .text_size(px(12.))
                                .child(t("filter.multi")),
                        ),
                );
                continue;
            }
            if f.value.is_boolean() {
                body = body.child(
                    row()
                        .flex_none()
                        .py_2()
                        .when(compact, |r| r.pl(px(128.)))
                        .child(Self::field_check(i, f, cx)),
                );
                continue;
            }
            let mut line = row()
                .flex_none()
                .gap_2()
                .when(compact || disk, |d| d.py_1())
                .when(!compact && !disk, |d| {
                    d.py_2().border_b_1().border_color(c.border)
                })
                .child(
                    div()
                        .w(px(if compact || disk { 120. } else { 212. }))
                        .flex_none()
                        .child(match f.key {
                            "big_count" if compact => t("prefs.limit"),
                            _ => f.title.clone(),
                        }),
                );
            if let Some(input) = &f.input {
                line = line.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .when(editor.section == Section::General, |d| d.max_w(px(154.)))
                        .child(field_input(input).cleanable(true)),
                );
                if compact && matches!(f.key, "included" | "excluded" | "reference") {
                    line = line.child(filters::browse(i, input.clone(), cx));
                }
                if compact && f.key == "min_size" {
                    let max = &editor.fields[i + 1];
                    line = line.child(max.title.clone()).child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(field_input(max.input.as_ref().unwrap()).cleanable(true)),
                    );
                }
            } else if let Some(input) = &f.area {
                line = line.child(div().flex_1().min_w_0().child(Textarea::new(input)));
                if f.key == "temp_suffixes" {
                    let input = input.clone();
                    line = line.child(button("reset-temp").label(t("btn.reset_temp")).on_click(
                        cx.listener(move |_, _, window, cx| {
                            input.update(cx, |s, cx| s.set_value("", window, cx))
                        }),
                    ));
                }
            } else {
                let mut choices = segments(c);
                for (j, &choice) in f.choices.iter().enumerate() {
                    let label = match (f.key, choice) {
                        ("disk_usage/detail_group_exp", _) => {
                            ["1%", "0.1%", "0.01%", "0.001%", "0.0001%", "0.00001%"][j].to_owned()
                        }
                        ("disk_usage/type_detect_mode", _) => t([
                            "opt.detect_ext_only",
                            "opt.detect_big",
                            "opt.detect_content",
                        ][j]),
                        ("duplicate/hash_algo", "Blake3") => "BLAKE3".into(),
                        ("duplicate/hash_algo", "Xxh3") => "XXH3".into(),
                        ("duplicate/hash_algo", "Crc32") => "CRC32".into(),
                        ("big_mode", "Biggest") => t("combo.big.biggest"),
                        ("big_mode", "Smallest") => t("combo.big.smallest"),
                        ("duplicate/method", _) => t([
                            "combo.dup_method.hash",
                            "combo.dup_method.name",
                            "combo.dup_method.size",
                            "combo.dup_method.size_and_name",
                        ][j]),
                        _ => choice.to_owned(),
                    };
                    choices = choices.child(
                        tab(
                            ("choice", i * 20 + j),
                            label,
                            display(&f.value) == choice,
                            c,
                        )
                        .when(f.key == "disk_usage/sunburst_levels", |d| {
                            d.w(px(44.)).justify_center()
                        })
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                if let Some(Sheet::Edit(e)) = &mut this.sheet {
                                    let field = &mut e.fields[i];
                                    field.value = parse(&field.value, choice, false).unwrap();
                                    if field.key == "similar_videos/preset" && choice != "Custom" {
                                        let mut o =
                                            dupclean_engine::tools::SimilarVideosOptions::default();
                                        o.apply_named_preset(choice);
                                        let data = serde_json::to_value(o).unwrap();
                                        for f in &e.fields {
                                            let k = f.key.split('/').next_back().unwrap();
                                            if !k.starts_with("audio_")
                                                && let Some(input) = &f.input
                                            {
                                                input.update(cx, |s, cx| {
                                                    s.set_value(display(&data[k]), window, cx)
                                                })
                                            }
                                        }
                                    }
                                    cx.notify()
                                }
                            },
                        )),
                    );
                }
                line = line.child(choices);
            }
            body = body.child(line);
            if f.key == "disk_usage/detail_group_exp" {
                body = body.child(
                    div()
                        .flex_none()
                        .pl(px(128.))
                        .text_size(px(12.))
                        .text_color(c.muted)
                        .child(t("disk.below")),
                );
            }
            if (compact && f.key == "min_size")
                || (editor.section == Section::Select && f.key == "max_size")
            {
                body = body.child(
                    row()
                        .flex_none()
                        .py_1()
                        .child(div().w(px(if compact || disk { 120. } else { 212. })))
                        .child(
                            grow()
                                .text_size(px(12.))
                                .text_color(c.muted)
                                .child(t("filter.units")),
                        ),
                )
            }
        }
        if disk {
            let mut types = row().flex_none().flex_wrap().gap_0();
            for (i, f) in editor
                .fields
                .iter()
                .enumerate()
                .filter(|(_, f)| f.value.is_boolean())
            {
                types = types.child(
                    div()
                        .w(relative(0.20))
                        .min_w(px(112.))
                        .py_2()
                        .child(Self::field_check(i, f, cx)),
                );
            }
            body = body
                .child(heading("disk.types").child(action(
                    "all-types",
                    t("disk.all"),
                    cx,
                    |this, cx| {
                        if let Some(Sheet::Edit(e)) = &mut this.sheet {
                            for f in e.fields.iter_mut().filter(|f| f.value.is_boolean()) {
                                f.value = Value::Bool(true);
                            }
                            cx.notify();
                        }
                    },
                )))
                .child(types);
        }
        col()
            .flex_1()
            .min_h_0()
            .when(!self.advanced_open(), |el| {
                el.child(self.sheet_header(editor.section.title(), c, cx))
            })
            .when(matches!(editor.section, Section::Preset(_)), |d| {
                let mut tabs = row().flex_none().px_4().pt_2();
                for (i, key) in ["filter.paths", "btn.tool_opts"].into_iter().enumerate() {
                    let tool = i == 1;
                    tabs = tabs.child(
                        tab(("preset-tab", i), t(key), editor.preset_tools == tool, c).on_click(
                            cx.listener(move |this, _, window, cx| {
                                if let Some(Sheet::Edit(e)) = &mut this.sheet {
                                    e.preset_tools = tool;
                                    this.keyboard.focus(window, cx);
                                    cx.notify();
                                }
                            }),
                        ),
                    );
                }
                if let Section::Preset(Some(i)) = editor.section
                    && !editor.use_current
                    && self.active_preset() != Some(i)
                    && !self.preset.included.is_empty()
                {
                    tabs = tabs.child(grow()).child(
                        button("from-current")
                            .label(t("prefs.from_current"))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                let Some(Sheet::Edit(e)) = &this.sheet else {
                                    return;
                                };
                                let Some(name) = e
                                    .fields
                                    .iter()
                                    .find(|f| f.key == "name")
                                    .and_then(|f| f.input.as_ref())
                                else {
                                    return;
                                };
                                let tab = e.preset_tools;
                                let mut source = this.source(Section::Preset(None));
                                source["name"] = Value::String(name.read(cx).value().to_string());
                                this.open_editor(
                                    Section::Preset(Some(i)),
                                    source,
                                    true,
                                    window,
                                    cx,
                                );
                                if let Some(Sheet::Edit(e)) = &mut this.sheet {
                                    e.preset_tools = tab;
                                }
                            })),
                    );
                }
                d.child(tabs)
            })
            .child(body)
            .child(
                row()
                    .flex_none()
                    .px_4()
                    .py_2()
                    .justify_end()
                    .border_t_1()
                    .border_color(c.border)
                    .bg(c.panel)
                    .when(editor.section == Section::Filters, |d| {
                        d.child(button("clear-filters").label(t("filter.clear")).on_click(
                            cx.listener(|this, _, window, cx| {
                                if let Some(Sheet::Edit(e)) = &mut this.sheet {
                                    for field in &mut e.fields {
                                        match field.key {
                                            "included" | "reference" => continue,
                                            "recursive" => field.value = Value::Bool(true),
                                            _ => {
                                                if let Some(input) = &field.input {
                                                    input.update(cx, |s, cx| {
                                                        s.set_value("", window, cx)
                                                    });
                                                }
                                            }
                                        }
                                    }
                                    e.error.clear();
                                    cx.notify();
                                }
                            }),
                        ))
                    })
                    .child(grow().text_color(rgb(0xda4545)).child(editor.error.clone()))
                    .child(
                        button("cancel-editor")
                            .label(t("btn.cancel"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.sheet = None;
                                this.keyboard.focus(window, cx);
                                cx.notify();
                            })),
                    )
                    .when(can_scan, |d| {
                        d.child(action("apply", t("btn.apply"), cx, |this, cx| {
                            this.submit_editor(false, cx)
                        }))
                    })
                    .child(primary(
                        "submit-editor",
                        t(match editor.section {
                            Section::Preset(None) => "prefs.save_use",
                            Section::Preset(Some(_)) => "prefs.save_changes",
                            Section::General => "prefs.save",
                            Section::Select => "btn.apply_custom_select",
                            _ if can_scan => "filter.scan",
                            _ => "btn.apply",
                        }),
                        cx,
                        move |this, cx| this.submit_editor(can_scan, cx),
                    )),
            )
            .into_any_element()
    }
    pub(super) fn submit_editor(&mut self, scan: bool, cx: &mut Context<Self>) {
        match self.apply_editor(cx) {
            Ok(()) if scan => self.start(cx),
            Err(e) => {
                if let Some(Sheet::Edit(editor)) = &mut self.sheet {
                    editor.error = e.to_string();
                    if matches!(editor.section, Section::Preset(_)) {
                        editor.preset_tools = editor.error == t("prefs.need_count")
                            || editor.error.starts_with(&t("opt.count"));
                    }
                    cx.notify();
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Section, display, parse};
    use dupclean_engine::{
        ToolKind,
        config::{AppConfig, Preset},
    };
    #[test]
    fn presets_require_scope_unique_name_and_valid_limits() {
        let mut p = Preset::default();
        let valid = |p: &Preset| super::validate_preset(p, &[], None).is_ok();
        assert!(!valid(&p));
        p.name = "Archive".into();
        assert!(!valid(&p));
        p.included.push(std::env::temp_dir());
        assert!(valid(&p));
        let saved = [p.clone()];
        p.name = "  archive ".into();
        assert!(super::validate_preset(&p, &saved, None).is_err());
        assert!(super::validate_preset(&p, &saved, Some(0)).is_ok());
        p.min_size = 20;
        p.max_size = 10;
        assert!(!valid(&p));
        p.max_size = 30;
        p.big_count = 0;
        assert!(!valid(&p));
        p.big_count = 10;
        p.name = "  ".into();
        assert!(!valid(&p));
    }

    #[test]
    fn schema_matches_persisted_types() {
        for section in ToolKind::all().iter().copied().map(Section::Tool).chain([
            Section::Select,
            Section::Preset(None),
            Section::General,
            Section::Filters,
        ]) {
            let source = match section {
                Section::General => serde_json::to_value(AppConfig::default()),
                Section::Select => serde_json::to_value(AppConfig::default().custom_select),
                _ => serde_json::to_value(Preset::default()),
            }
            .unwrap();
            for spec in section.fields() {
                let mut parts = spec.split(':');
                let key = parts.next().unwrap();
                let value = source.pointer(&format!("/{key}")).expect(key);
                if let Some(options) = parts.nth(1) {
                    for choice in options.split(',') {
                        let mut data = source.clone();
                        *data.pointer_mut(&format!("/{key}")).unwrap() =
                            parse(value, choice, false).unwrap();
                        serde_json::from_value::<Preset>(data).unwrap();
                    }
                }
                if !value.is_boolean() {
                    assert_eq!(
                        parse(
                            value,
                            &display(value),
                            section == Section::Select && key.ends_with("_size")
                        )
                        .unwrap(),
                        *value,
                        "{key}"
                    )
                }
            }
        }
    }
}
