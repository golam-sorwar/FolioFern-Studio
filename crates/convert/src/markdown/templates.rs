//! Working examples for every kind of drawing. The numbers and places in them are made up, and their titles
//! say so.
use ff_core::MdDrawingTemplate;

/// Group, name, language of the fence, and source.
type Template = (&'static str, &'static str, &'static str, &'static str);
const ALL: [Template; 38] = [
    (
        "Diagrams",
        "Flowchart",
        "mermaid",
        r##"flowchart TD
    A[Letter arrives] --> B{Is it a bill?}
    B -- Yes --> C[Pay it]
    B -- No --> D[File it]
    C --> D
"##,
    ),
    (
        "Diagrams",
        "Decision tree",
        "mermaid",
        r##"flowchart LR
    Q1{Rain today?} -->|Yes| Q2{Far to go?}
    Q1 -->|No| Walk([Walk])
    Q2 -->|Yes| Bus([Take the bus])
    Q2 -->|No| Umbrella([Take an umbrella])
"##,
    ),
    (
        "Diagrams",
        "Organisation chart",
        "mermaid",
        r##"flowchart TD
    Head["<b>Head</b><br/>Name"] --> Office["<b>Office</b><br/>Name"]
    Head --> Works["<b>Workshop</b><br/>Name"]
    Head --> Sales["<b>Sales</b><br/>Name"]
    Works --> Night["<b>Night shift</b><br/>Name"]
"##,
    ),
    (
        "Diagrams",
        "Activity flow",
        "plantuml",
        r##"@startuml
start
:Open the document;
if (Is it complete?) then (yes)
  :Sign it;
else (no)
  :Ask for the missing pages;
endif
fork
  :Print a copy;
fork again
  :Store the file;
end fork
stop
@enduml
"##,
    ),
    (
        "Diagrams",
        "Mind map",
        "mermaid",
        r##"mindmap
  root((Garden))
    Spring
      Sow
      Prune
    Summer
      Water
    Autumn
      Harvest
"##,
    ),
    (
        "Diagrams",
        "Graph (DOT)",
        "dot",
        r##"digraph {
    rankdir=LR
    node [shape=box, style=rounded]
    source -> parser -> tree
    tree -> page [label="layout"]
    tree -> index [style=dashed]
}
"##,
    ),
    (
        "Diagrams",
        "Quadrants",
        "mermaid",
        r##"quadrantChart
    title What to do first (example)
    x-axis Little work --> Much work
    y-axis Little use --> Much use
    quadrant-1 Plan
    quadrant-2 Do now
    quadrant-3 Perhaps
    quadrant-4 Leave
    New sign: [0.2, 0.8]
    New roof: [0.8, 0.9]
    New logo: [0.6, 0.2]
"##,
    ),
    (
        "Diagrams",
        "Flow of amounts",
        "mermaid",
        r##"sankey
Income,Rent,800
Income,Food,400
Income,Savings,300
Savings,Holiday,200
"##,
    ),
    (
        "Software",
        "Sequence",
        "mermaid",
        r##"sequenceDiagram
    actor Reader
    participant Desk
    participant Shelf
    Reader->>Desk: Asks for a book
    Desk->>+Shelf: Looks it up
    Shelf-->>-Desk: Place
    alt Found
        Desk-->>Reader: Hands it over
    else Lent out
        Desk-->>Reader: Notes the name
    end
"##,
    ),
    (
        "Software",
        "Classes",
        "mermaid",
        r##"classDiagram
    class Shape {
        <<abstract>>
        +String name
        +area() double
    }
    class Circle {
        -double radius
        +area() double
    }
    Shape <|-- Circle
    Drawing "1" *-- "0..n" Shape : holds
"##,
    ),
    (
        "Software",
        "States",
        "mermaid",
        r##"stateDiagram-v2
    [*] --> Draft
    Draft --> Review : hand in
    Review --> Draft : send back
    Review --> Published : accept
    Published --> [*]
"##,
    ),
    (
        "Software",
        "Database relationships",
        "mermaid",
        r##"erDiagram
    CUSTOMER ||--o{ ORDER : places
    ORDER ||--|{ LINE : contains
    PRODUCT ||--o{ LINE : "is in"
    CUSTOMER {
        int id PK
        string name
    }
    ORDER {
        int id PK
        int customer_id FK
        date placed
    }
"##,
    ),
    (
        "Software",
        "Architecture",
        "mermaid",
        r##"architecture-beta
    group home(cloud)[Home network]
    service web(server)[Web server] in home
    service db(database)[Database] in home
    service store(disk)[Storage] in home
    web:R -- L:db
    db:B -- T:store
"##,
    ),
    (
        "Software",
        "Network",
        "mermaid",
        r##"flowchart TD
    Net((Internet)) --- Router[Router]
    Router --- Switch[[Switch]]
    subgraph Office
        Switch --- PC1[Desk 1]
        Switch --- PC2[Desk 2]
        Switch --- Files[(File store)]
    end
"##,
    ),
    (
        "Software",
        "Git history",
        "mermaid",
        r##"gitGraph
    commit id: "Start"
    branch feature
    commit id: "Try"
    commit id: "Finish"
    checkout main
    commit id: "Fix"
    merge feature tag: "v1"
"##,
    ),
    (
        "Software",
        "Use cases",
        "plantuml",
        r##"@startuml
left to right direction
actor Guest
actor Cook
rectangle Restaurant {
  usecase "Order food" as Order
  usecase "Pay" as Pay
  usecase "Prepare food" as Prepare
}
Guest --> Order
Guest --> Pay
Cook --> Prepare
Order ..> Prepare : starts
@enduml
"##,
    ),
    (
        "Software",
        "Components",
        "plantuml",
        r##"@startuml
package "Application" {
  [Page] as page
  [Engine] as engine
  interface "Requests" as api
}
database "Files" as files
page --> api
api --> engine
engine --> files : reads
@enduml
"##,
    ),
    (
        "Software",
        "Deployment",
        "plantuml",
        r##"@startuml
node "Web server" {
  artifact site.zip
  component Service
}
node "Data server" {
  database Records
}
cloud Internet
Internet --> Service : HTTPS
Service --> Records
@enduml
"##,
    ),
    (
        "Plans",
        "User journey",
        "mermaid",
        r##"journey
    title A visit to the library
    section Arrive
      Find the door: 4: Visitor
      Ask at the desk: 5: Visitor, Staff
    section Borrow
      Search the shelf: 2: Visitor
      Take the book home: 5: Visitor
"##,
    ),
    (
        "Plans",
        "Gantt plan",
        "mermaid",
        r##"gantt
    title Move to the new office (example)
    dateFormat YYYY-MM-DD
    section Before
    Plan rooms    :done, plan, 2024-03-04, 5d
    Order desks   :active, desks, after plan, 10d
    section Move
    Carry boxes   :crit, move, after desks, 3d
    Open again    :milestone, after move, 0d
"##,
    ),
    (
        "Plans",
        "Timeline",
        "mermaid",
        r##"timeline
    title Our house (example)
    1920 : Built
    1955 : New roof
         : Garden laid out
    2010 : Repaired
"##,
    ),
    (
        "Charts",
        "Bar chart",
        "chart",
        r##"{
  "title": "Books lent (example)",
  "mark": "bar",
  "data": {"values": [
    {"day": "Mon", "books": 28},
    {"day": "Tue", "books": 55},
    {"day": "Wed", "books": 43},
    {"day": "Thu", "books": 61}
  ]},
  "encoding": {
    "x": {"field": "day", "type": "nominal", "sort": null, "title": "Day"},
    "y": {"field": "books", "type": "quantitative", "title": "Books"}
  }
}
"##,
    ),
    (
        "Charts",
        "Grouped bars",
        "chart",
        r##"{
  "title": "Boxes sold (example)",
  "mark": "bar",
  "data": {"values": [
    {"month": "Jan", "shop": "North", "sold": 28},
    {"month": "Jan", "shop": "South", "sold": 19},
    {"month": "Feb", "shop": "North", "sold": 35},
    {"month": "Feb", "shop": "South", "sold": 22},
    {"month": "Mar", "shop": "North", "sold": 31},
    {"month": "Mar", "shop": "South", "sold": 30}
  ]},
  "encoding": {
    "x": {"field": "month", "type": "nominal", "sort": null, "title": "Month"},
    "xOffset": {"field": "shop"},
    "y": {"field": "sold", "type": "quantitative", "title": "Boxes"},
    "color": {"field": "shop", "title": "Shop"}
  }
}
"##,
    ),
    (
        "Charts",
        "Stacked bars",
        "chart",
        r##"{
  "title": "Boxes sold (example)",
  "mark": "bar",
  "data": {"values": [
    {"month": "Jan", "shop": "North", "sold": 28},
    {"month": "Jan", "shop": "South", "sold": 19},
    {"month": "Feb", "shop": "North", "sold": 35},
    {"month": "Feb", "shop": "South", "sold": 22},
    {"month": "Mar", "shop": "North", "sold": 31},
    {"month": "Mar", "shop": "South", "sold": 30}
  ]},
  "encoding": {
    "x": {"field": "month", "type": "nominal", "sort": null, "title": "Month"},
    "y": {"field": "sold", "type": "quantitative", "title": "Boxes"},
    "color": {"field": "shop", "title": "Shop"}
  }
}
"##,
    ),
    (
        "Charts",
        "Line chart",
        "chart",
        r##"{
  "title": "Temperature at noon (example)",
  "mark": {"type": "line", "point": true},
  "data": {"values": [
    {"day": "2024-05-01", "degrees": 14.5},
    {"day": "2024-05-02", "degrees": 16},
    {"day": "2024-05-03", "degrees": 15.2},
    {"day": "2024-05-04", "degrees": 18.9},
    {"day": "2024-05-05", "degrees": 21.4}
  ]},
  "encoding": {
    "x": {"field": "day", "type": "temporal", "title": "Day"},
    "y": {"field": "degrees", "type": "quantitative", "title": "Temperature (\u00b0C)"}
  }
}
"##,
    ),
    (
        "Charts",
        "Area chart",
        "chart",
        r##"{
  "title": "Water in the tank (example)",
  "mark": "area",
  "data": {"values": [
    {"hour": 0, "litres": 400},
    {"hour": 6, "litres": 380},
    {"hour": 12, "litres": 240},
    {"hour": 18, "litres": 310},
    {"hour": 24, "litres": 420}
  ]},
  "encoding": {
    "x": {"field": "hour", "type": "quantitative", "title": "Hour"},
    "y": {"field": "litres", "type": "quantitative", "title": "Water (l)"}
  }
}
"##,
    ),
    (
        "Charts",
        "Scatter chart",
        "chart",
        r##"{
  "title": "Leaves (example)",
  "mark": "point",
  "data": {"values": [
    {"length": 5.1, "width": 3.5, "tree": "Oak"},
    {"length": 6.4, "width": 3.9, "tree": "Oak"},
    {"length": 5.8, "width": 3.6, "tree": "Oak"},
    {"length": 7.2, "width": 5.8, "tree": "Maple"},
    {"length": 8.1, "width": 6.6, "tree": "Maple"},
    {"length": 6.9, "width": 5.9, "tree": "Maple"}
  ]},
  "encoding": {
    "x": {"field": "length", "type": "quantitative", "title": "Length (cm)", "scale": {"zero": false}},
    "y": {"field": "width", "type": "quantitative", "title": "Width (cm)", "scale": {"zero": false}},
    "color": {"field": "tree", "title": "Tree"},
    "shape": {"field": "tree"}
  }
}
"##,
    ),
    (
        "Charts",
        "Heat map",
        "chart",
        r##"{
  "title": "Visitors (example)",
  "mark": "rect",
  "data": {"values": [
    {"day": "Mon", "time": "Morning", "visitors": 4},
    {"day": "Mon", "time": "Noon", "visitors": 12},
    {"day": "Mon", "time": "Evening", "visitors": 9},
    {"day": "Tue", "time": "Morning", "visitors": 6},
    {"day": "Tue", "time": "Noon", "visitors": 15},
    {"day": "Tue", "time": "Evening", "visitors": 7},
    {"day": "Wed", "time": "Morning", "visitors": 3},
    {"day": "Wed", "time": "Noon", "visitors": 18},
    {"day": "Wed", "time": "Evening", "visitors": 11}
  ]},
  "encoding": {
    "x": {"field": "day", "type": "nominal", "sort": null, "title": "Day"},
    "y": {"field": "time", "type": "nominal", "sort": null, "title": "Time"},
    "color": {"field": "visitors", "type": "quantitative", "title": "Visitors"}
  }
}
"##,
    ),
    (
        "Charts",
        "Histogram",
        "chart",
        r##"{
  "title": "Waiting times (example)",
  "mark": "bar",
  "data": {"values": [
    {"minutes": 2},
    {"minutes": 3},
    {"minutes": 3},
    {"minutes": 5},
    {"minutes": 6},
    {"minutes": 6},
    {"minutes": 7},
    {"minutes": 7},
    {"minutes": 8},
    {"minutes": 9},
    {"minutes": 11},
    {"minutes": 12},
    {"minutes": 14},
    {"minutes": 17}
  ]},
  "encoding": {
    "x": {"field": "minutes", "type": "quantitative", "bin": true, "title": "Minutes"},
    "y": {"aggregate": "count", "type": "quantitative", "title": "People"}
  }
}
"##,
    ),
    (
        "Charts",
        "Ring chart",
        "chart",
        r##"{
  "title": "Hours of a day (example)",
  "mark": {"type": "arc", "innerRadius": 50},
  "data": {"values": [
    {"what": "Sleep", "hours": 8},
    {"what": "Work", "hours": 8},
    {"what": "Other", "hours": 8}
  ]},
  "encoding": {
    "theta": {"field": "hours", "type": "quantitative"},
    "color": {"field": "what", "title": "Hours"}
  }
}
"##,
    ),
    (
        "Charts",
        "Chart from a file",
        "chart",
        r##"{
  "title": "Rows of a chosen file",
  "mark": "bar",
  "data": {"url": "data.csv"},
  "encoding": {
    "x": {"field": "name", "type": "nominal"},
    "y": {"field": "amount", "type": "quantitative"}
  }
}
"##,
    ),
    (
        "Charts",
        "Pie chart",
        "mermaid",
        r##"pie showData
    title Votes (example)
    "Yes" : 42
    "No" : 23
    "Not given" : 5
"##,
    ),
    (
        "Charts",
        "XY chart",
        "mermaid",
        r##"xychart-beta
    title "Rain in a year (example)"
    x-axis [Spring, Summer, Autumn, Winter]
    y-axis "Rain (mm)" 0 --> 300
    bar [180, 120, 240, 210]
    line [180, 120, 240, 210]
"##,
    ),
    (
        "Maps",
        "Map with markers",
        "map",
        r##"{
  "title": "Three stops (example)",
  "grid": true,
  "points": {
    "data": {"values": [
      {"name": "First", "latitude": 47.1, "longitude": 8.2, "visitors": 120},
      {"name": "Second", "latitude": 47.9, "longitude": 9.6, "visitors": 480},
      {"name": "Third", "latitude": 46.8, "longitude": 10.4, "visitors": 260}
    ]},
    "label": "name",
    "size": "visitors"
  }
}
"##,
    ),
    (
        "Maps",
        "Shaded regions",
        "map",
        r##"{
  "title": "Rain on an island (example)",
  "regions": {
    "data": {"type": "FeatureCollection", "features": [
      {"type": "Feature", "id": "N", "properties": {"name": "North"}, "geometry": {"type": "Polygon",
        "coordinates": [[[0, 10], [8, 12], [16, 9], [14, 4], [5, 3], [0, 10]], [[6, 7], [6, 9], [9, 9], [9, 7], [6, 7]]]}},
      {"type": "Feature", "id": "S", "properties": {"name": "South"}, "geometry": {"type": "Polygon",
        "coordinates": [[[5, 3], [14, 4], [15, -4], [8, -6], [5, 3]]]}}
    ]},
    "key": "region",
    "rows": {"values": [{"region": "N", "rain": 820}, {"region": "S", "rain": 1140}]},
    "value": "rain",
    "legend": "Rain (mm)"
  }
}
"##,
    ),
    (
        "Maps",
        "Map on a chosen outline",
        "map",
        r##"{
  "base": {"data": "outline.geojson", "attribution": "Name of who made the outline"},
  "points": {
    "data": {"url": "places.csv"},
    "longitude": "longitude",
    "latitude": "latitude",
    "label": "name"
  }
}
"##,
    ),
    (
        "Maps",
        "GeoJSON",
        "geojson",
        r##"{
  "type": "FeatureCollection",
  "features": [
    {"type": "Feature", "properties": {"name": "Path", "stroke": "#b3261e", "stroke-width": 3},
     "geometry": {"type": "LineString", "coordinates": [[8.2, 47.1], [8.9, 47.6], [9.6, 47.9]]}},
    {"type": "Feature", "properties": {"name": "Hut", "marker-color": "#1a7f37"},
     "geometry": {"type": "Point", "coordinates": [8.9, 47.6]}}
  ]
}
"##,
    ),
    (
        "Maps",
        "TopoJSON",
        "topojson",
        r##"{
  "type": "Topology",
  "map": {"title": "Neighbours (example)", "regions": {"color": "side", "label": "side"}},
  "arcs": [[[10, 0], [10, 20]], [[10, 20], [0, 20], [0, 0], [10, 0]], [[10, 20], [20, 20], [20, 0], [10, 0]]],
  "objects": {"sides": {"type": "GeometryCollection", "geometries": [
    {"type": "Polygon", "arcs": [[0, 1]], "properties": {"side": "West"}},
    {"type": "Polygon", "arcs": [[-1, -3]], "properties": {"side": "East"}}
  ]}}
}
"##,
    ),
];

pub fn all() -> Vec<MdDrawingTemplate> {
    ALL.iter()
        .map(|t| MdDrawingTemplate {
            group: t.0.into(),
            name: t.1.into(),
            language: t.2.into(),
            source: t.3.into(),
        })
        .collect()
}
