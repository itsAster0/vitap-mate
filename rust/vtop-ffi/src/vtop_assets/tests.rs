use super::*;

#[test]
fn versioned_files_wait_a_day_scripts_check_first() {
    let plan = |path: &str, checked| vtop_asset_plan(path.into(), checked, DAY_MS);
    assert_eq!(plan("/vtop/content", Some(0)), VtopAssetPlan::Pass);
    assert_eq!(plan("/vtop/assets/../x.css", None), VtopAssetPlan::Pass);
    assert_eq!(plan("/vtop/assets/a.css", None), VtopAssetPlan::Fetch);
    assert_eq!(
        plan("/vtop/assets/a.JS", Some(DAY_MS)),
        VtopAssetPlan::CheckFirst
    );
    assert_eq!(
        plan("/vtop/webjars/j.js", Some(1)),
        VtopAssetPlan::Serve { recheck: false }
    );
    assert_eq!(
        plan("/vtop/webjars/j.js", Some(0)),
        VtopAssetPlan::Serve { recheck: true }
    );
    assert_eq!(
        plan("/vtop/assets/a.png", Some(DAY_MS - 1)),
        VtopAssetPlan::Serve { recheck: false }
    );
}
