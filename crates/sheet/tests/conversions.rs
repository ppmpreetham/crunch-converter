use crunch_testing::snapshot;

snapshot!(
    csv_to_markdown,
    crunch_sheet::convert,
    Csv -> Markdown,
    "
    name,price
    tea,3.5
    pipe | cell,10
    "
);

snapshot!(
    csv_to_json,
    crunch_sheet::convert,
    Csv -> Json,
    "
    city,people
    Oslo,709000
    Bergen
    "
);

snapshot!(
    csv_to_tsv,
    crunch_sheet::convert,
    Csv -> Tsv,
    r#"
    a,"b, quoted"
    1,2
    "#
);

snapshot!(
    json_objects_to_csv,
    crunch_sheet::convert,
    Json -> Csv,
    r#"
    [{"id": 1, "tag": "x"}, {"id": 2, "note": true}]
    "#
);

snapshot!(
    excel_round_trip,
    crunch_sheet::convert,
    Csv -> Xlsx -> Csv,
    "
    item,count,flag
    apples,12,yes
    "
);
