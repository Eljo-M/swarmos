// SPDX-License-Identifier: MIT
//! Native horizontal bar chart with fixed references to a local numeric table.
use super::*;
use std::collections::BTreeMap;
pub(super) type Bins = Vec<(String, usize)>;
pub(super) fn bins(b: &Brief) -> Bins {
    let mut years = BTreeMap::new();
    for s in &b.sources {
        *years.entry(s.year).or_insert(0usize) += 1;
    }
    let unknown = years.remove(&0);
    let earlier = years.len().saturating_sub(5);
    let mut bins = Vec::new();
    if let (true, Some(start)) = (earlier > 0, years.keys().nth(earlier)) {
        bins.push((
            format!("Before {start}"),
            years.values().take(earlier).sum(),
        ));
    }
    bins.extend(
        years
            .into_iter()
            .skip(earlier)
            .map(|(year, n)| (year.to_string(), n)),
    );
    if let Some(n) = unknown {
        bins.push(("Undated".into(), n))
    }
    bins
}
pub(super) fn add(p: &mut Package, bins: &Bins, ppt: bool) -> Result<()> {
    let count = bins.len();
    let last = count + 1;
    let cat: String = bins
        .iter()
        .enumerate()
        .map(|(i, (year, _))| format!(r#"<c:pt idx="{i}"><c:v>{year}</c:v></c:pt>"#))
        .collect();
    let values: String = bins
        .iter()
        .enumerate()
        .map(|(i, (_, n))| format!(r#"<c:pt idx="{i}"><c:v>{n}</c:v></c:pt>"#))
        .collect();
    let max = bins.iter().map(|(_, n)| *n).max().unwrap_or(1);
    let upper = max + max.div_ceil(4);
    let size = if ppt { 1500 } else { 1150 };
    let text = format!(
        r#"<c:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz="{size}"><a:solidFill><a:srgbClr val="{INK}"/></a:solidFill><a:latin typeface="Calibri"/></a:defRPr></a:pPr><a:endParaRPr lang="en-US"/></a:p></c:txPr>"#
    );
    let embed = if ppt {
        r#"<c:externalData r:id="rId1"><c:autoUpdate val="0"/></c:externalData>"#
    } else {
        ""
    };
    let xml = format!(
        r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="{DRAW}" xmlns:r="{DOC}">
<c:lang val="en-US"/><c:chart><c:autoTitleDeleted val="1"/><c:plotArea><c:layout/>
<c:barChart><c:barDir val="bar"/><c:grouping val="clustered"/><c:varyColors val="0"/>
<c:ser><c:idx val="0"/><c:order val="0"/><c:tx><c:v>Sources</c:v></c:tx>
<c:spPr><a:solidFill><a:srgbClr val="{GREEN}"/></a:solidFill><a:ln><a:noFill/></a:ln></c:spPr>
<c:cat><c:strRef><c:f>Coverage!$A$2:$A${last}</c:f><c:strCache><c:ptCount val="{count}"/>{cat}</c:strCache></c:strRef></c:cat>
<c:val><c:numRef><c:f>Coverage!$B$2:$B${last}</c:f><c:numCache><c:formatCode>0</c:formatCode><c:ptCount val="{count}"/>{values}</c:numCache></c:numRef></c:val>
</c:ser><c:dLbls><c:numFmt formatCode="0" sourceLinked="0"/>{text}<c:dLblPos val="outEnd"/><c:showLegendKey val="0"/><c:showVal val="1"/><c:showCatName val="0"/><c:showSerName val="0"/></c:dLbls>
<c:gapWidth val="85"/><c:axId val="100"/><c:axId val="200"/></c:barChart>
<c:catAx><c:axId val="100"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="l"/><c:majorTickMark val="none"/><c:minorTickMark val="none"/><c:tickLblPos val="low"/>
<c:spPr><a:ln><a:noFill/></a:ln></c:spPr>{text}<c:crossAx val="200"/><c:crosses val="autoZero"/><c:lblAlgn val="ctr"/><c:lblOffset val="100"/><c:tickLblSkip val="1"/></c:catAx>
<c:valAx><c:axId val="200"/><c:scaling><c:orientation val="minMax"/><c:max val="{upper}"/><c:min val="0"/></c:scaling><c:delete val="1"/><c:axPos val="b"/><c:numFmt formatCode="0" sourceLinked="0"/><c:tickLblPos val="none"/><c:crossAx val="100"/><c:crosses val="autoZero"/><c:crossBetween val="between"/></c:valAx>
</c:plotArea><c:plotVisOnly val="1"/><c:dispBlanksAs val="zero"/></c:chart>
<c:spPr><a:noFill/><a:ln><a:noFill/></a:ln></c:spPr>{embed}</c:chartSpace>"#
    );
    if ppt {
        p.rels(
            "ppt/charts/chart1.xml",
            &[("package", "../embeddings/Coverage.xlsx".into())],
        )?;
    }
    p.xml(
        if ppt {
            "ppt/charts/chart1.xml"
        } else {
            "xl/charts/chart1.xml"
        },
        "drawingml.chart+xml",
        xml,
    )
}
