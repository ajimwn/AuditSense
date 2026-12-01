use leptos::prelude::*;

#[derive(Clone, Copy)]
pub struct DonutSegment {
    pub value: usize,
    pub color: &'static str,
}

#[component]
pub fn DonutChart(
    segments: Vec<DonutSegment>,
    #[prop(default = 180)] size: u32,
    #[prop(default = 24.0)] stroke_width: f64,
    #[prop(default = 4.0)] gap_px: f64,
    #[prop(default = None)] center_label: Option<String>,
    #[prop(default = None)] center_sublabel: Option<String>,
) -> impl IntoView {
    let total: usize = segments.iter().map(|s| s.value).sum();
    let s_f = size as f64;
    let cx = s_f / 2.0;
    let radius = (s_f - stroke_width) / 2.0 - 2.0;
    let circumference = 2.0 * std::f64::consts::PI * radius;

    let size_str = size.to_string();
    let view_box = format!("0 0 {size} {size}");

    let center_overlay = center_label.map(|lbl| {
        view! {
            <div style="position:absolute;inset:0;display:flex;flex-direction:column;align-items:center;justify-content:center;pointer-events:none;">
                <span class="font-manrope" style="font-size:26px;font-weight:900;color:#0F172A;line-height:1;">
                    {lbl}
                </span>
                {center_sublabel.map(|sub| view! {
                    <span style="margin-top:4px;font-size:10px;font-weight:800;color:#64748B;letter-spacing:0.8px;text-transform:uppercase;">
                        {sub}
                    </span>
                })}
            </div>
        }
    });

    if total == 0 {
        return view! {
            <div style=format!("position:relative;width:{size}px;height:{size}px;display:inline-block;")>
                <svg width=size_str.clone() height=size_str viewBox=view_box style="display:block;">
                    <circle
                        cx=format!("{cx:.2}")
                        cy=format!("{cx:.2}")
                        r=format!("{radius:.2}")
                        fill="none"
                        stroke="#E2E8F0"
                        stroke-width=format!("{stroke_width:.2}")
                    />
                </svg>
                {center_overlay}
            </div>
        }
        .into_any();
    }

    let non_zero_count = segments.iter().filter(|s| s.value > 0).count();
    let effective_gap = if non_zero_count > 1 { gap_px } else { 0.0 };

    let mut offset = 0.0;
    let circles: Vec<_> = segments
        .into_iter()
        .filter(|seg| seg.value > 0)
        .map(|seg| {
            let frac = seg.value as f64 / total as f64;
            let raw_len = frac * circumference;
            let dash_len = (raw_len - effective_gap).max(1.0);
            let dash_array = format!("{dash_len:.2} {circumference:.2}");
            let dash_offset = format!("{:.2}", -offset);
            offset += raw_len;
            view! {
                <circle
                    cx=format!("{cx:.2}")
                    cy=format!("{cx:.2}")
                    r=format!("{radius:.2}")
                    fill="none"
                    stroke=seg.color
                    stroke-width=format!("{stroke_width:.2}")
                    stroke-dasharray=dash_array
                    stroke-dashoffset=dash_offset
                    stroke-linecap="butt"
                    transform=format!("rotate(-90 {cx:.2} {cx:.2})")
                />
            }
        })
        .collect();

    view! {
        <div style=format!("position:relative;width:{size}px;height:{size}px;display:inline-block;")>
            <svg width=size_str.clone() height=size_str viewBox=view_box style="display:block;">
                <circle
                    cx=format!("{cx:.2}")
                    cy=format!("{cx:.2}")
                    r=format!("{radius:.2}")
                    fill="none"
                    stroke="#F1F5F9"
                    stroke-width=format!("{stroke_width:.2}")
                />
                {circles}
            </svg>
            {center_overlay}
        </div>
    }
    .into_any()
}
