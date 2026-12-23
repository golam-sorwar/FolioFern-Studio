# Diagrams, charts and maps in Markdown

A fence with one of the languages below becomes a drawing. Everything is drawn on your computer by QuireHut itself: no address, file or script that a source names is ever followed. A chart or map can use a CSV, TSV, JSON, GeoJSON or TopoJSON file only when you choose that file together with the document.

A source with a mistake is never drawn in part. It stays in the PDF as you wrote it, and the message names its line and column. What a drawing leaves out is named the same way.

## Which language draws what

| Language of the fence | What is drawn | Grammar |
| --- | --- | --- |
| `mermaid` | Flowchart, sequence, classes, states, entities, architecture, mind map, journey, Gantt, timeline, Git graph, pie, XY, quadrants, Sankey | Mermaid, without the parts named below |
| `flowchart`, `flow`, `sequence` | The same flowchart and sequence | Mermaid; the first line can be left out |
| `dot`, `graphviz` | Graphs | DOT, always placed in ranks |
| `plantuml`, `puml`, `uml` | Sequence, use cases, classes, components, deployment, activity, states | A part of PlantUML |
| `chart`, `vega-lite` | Charts from data | A part of Vega-Lite |
| `geojson`, `topojson` | Shapes | GeoJSON or TopoJSON, with settings under `map` |
| `map` | Maps from shapes and rows | A grammar of QuireHut's own, in JSON |
| `d2`, `vega`, `echarts`, `plot` | Nothing: the source is shown and named | – |

Decision trees, organisation charts and networks have no grammar of their own. They are flowcharts, as the examples show.

## Where a drawing can go

“Yes” means that a test makes the file and reads it again.

| | Preview | PDF of the document | SVG file | PNG file | HTML | DOCX |
| --- | --- | --- | --- | --- | --- | --- |
| Diagrams | Engine only | Yes | Yes | Yes | No | No |
| Charts | Engine only | Yes | Yes | Yes | No | No |
| Maps | Engine only | Yes | Yes | Yes | No | No |
| Exact numbers as a table | Engine only | Yes, with `data=table` | No | No | No | No |
| Words when you point at a part | Engine only | No | Yes | No | No | No |
| Description for people who cannot see it | Engine only | No | Yes | No | No | No |
| Words that can be selected and searched | No | Yes | No, they are outlines | No | No | No |

“Engine only” means that the engine makes it and the page of Markdown Studio does not show it yet. SVG and PNG files of one drawing are made by the engine as well and have no button yet. Markdown cannot be saved as HTML or DOCX with drawings.

## Wishes behind the language

They stand in braces in the first line of the fence:

```mermaid {theme=grey caption="How a letter is handled" width=60%}
flowchart LR
    A[Letter] --> B[Desk]
```

| Wish | Effect |
| --- | --- |
| `theme=grey` | Greys with enough contrast for print |
| `caption="…"` | Words below the drawing |
| `width=60%` | Share of the width of the page |
| `fit=turn` | Turns a wide drawing on its page |
| `fit=tiles` | Divides a large drawing over several pages, with the place of each part below it |
| `data=table` | Lists the exact numbers of a chart or map below it |

A drawing is made smaller until it fits on the page. When its letters get too small to read, a warning suggests `fit=turn` or `fit=tiles`.

## Mermaid

**Flowchart**

```mermaid
flowchart TD
    A[Letter arrives] --> B{Is it a bill?}
    B -- Yes --> C[Pay it]
    B -- No --> D[File it]
    C --> D
```

**Decision tree**

```mermaid
flowchart LR
    Q1{Rain today?} -->|Yes| Q2{Far to go?}
    Q1 -->|No| Walk([Walk])
    Q2 -->|Yes| Bus([Take the bus])
    Q2 -->|No| Umbrella([Take an umbrella])
```

**Organisation chart**

```mermaid
flowchart TD
    Head["<b>Head</b><br/>Name"] --> Office["<b>Office</b><br/>Name"]
    Head --> Works["<b>Workshop</b><br/>Name"]
    Head --> Sales["<b>Sales</b><br/>Name"]
    Works --> Night["<b>Night shift</b><br/>Name"]
```

**Network**

```mermaid
flowchart TD
    Net((Internet)) --- Router[Router]
    Router --- Switch[[Switch]]
    subgraph Office
        Switch --- PC1[Desk 1]
        Switch --- PC2[Desk 2]
        Switch --- Files[(File store)]
    end
```

**Mind map**

```mermaid
mindmap
  root((Garden))
    Spring
      Sow
      Prune
    Summer
      Water
    Autumn
      Harvest
```

**Sequence**

```mermaid
sequenceDiagram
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
```

**Classes**

```mermaid
classDiagram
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
```

**States**

```mermaid
stateDiagram-v2
    [*] --> Draft
    Draft --> Review : hand in
    Review --> Draft : send back
    Review --> Published : accept
    Published --> [*]
```

**Database relationships**

```mermaid
erDiagram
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
```

**Architecture**

```mermaid
architecture-beta
    group home(cloud)[Home network]
    service web(server)[Web server] in home
    service db(database)[Database] in home
    service store(disk)[Storage] in home
    web:R -- L:db
    db:B -- T:store
```

**Git history**

```mermaid
gitGraph
    commit id: "Start"
    branch feature
    commit id: "Try"
    commit id: "Finish"
    checkout main
    commit id: "Fix"
    merge feature tag: "v1"
```

**User journey**

```mermaid
journey
    title A visit to the library
    section Arrive
      Find the door: 4: Visitor
      Ask at the desk: 5: Visitor, Staff
    section Borrow
      Search the shelf: 2: Visitor
      Take the book home: 5: Visitor
```

**Gantt plan**

```mermaid
gantt
    title Move to the new office (example)
    dateFormat YYYY-MM-DD
    section Before
    Plan rooms    :done, plan, 2024-03-04, 5d
    Order desks   :active, desks, after plan, 10d
    section Move
    Carry boxes   :crit, move, after desks, 3d
    Open again    :milestone, after move, 0d
```

**Timeline**

```mermaid
timeline
    title Our house (example)
    1920 : Built
    1955 : New roof
         : Garden laid out
    2010 : Repaired
```

**Pie chart**

```mermaid
pie showData
    title Votes (example)
    "Yes" : 42
    "No" : 23
    "Not given" : 5
```

**XY chart**

```mermaid
xychart-beta
    title "Rain in a year (example)"
    x-axis [Spring, Summer, Autumn, Winter]
    y-axis "Rain (mm)" 0 --> 300
    bar [180, 120, 240, 210]
    line [180, 120, 240, 210]
```

**Quadrants**

```mermaid
quadrantChart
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
```

**Flow of amounts**

```mermaid
sankey
Income,Rent,800
Income,Food,400
Income,Savings,300
Savings,Holiday,200
```

| Kind | Works | Does not |
| --- | --- | --- |
| Flowchart | Directions, the usual shapes, groups in groups with their own direction, line kinds, tips and lengths, words on lines, `&`, `classDef`, `class`, `style`, `linkStyle`, comments | Pictures and icons; links and `click` stay out and are named |
| Sequence | Participants, actors, boxes, all arrows, activation, notes, `alt`, `opt`, `loop`, `par`, `critical`, `break`, `rect`, `autonumber`, create and destroy | Links and menus |
| Classes | Members, signs, generics, all relations, numbers at the ends, notes, packages, styles | Links |
| States | States in states, choice, fork, join, notes, parallel parts, styles | History |
| Entities | Relations with all four ends, fields with keys and comments | – |
| Architecture | Groups, services, junctions, sides, five icons (`cloud`, `database`, `disk`, `internet`, `server`) | Other icons, which need a download |
| Mind map, timeline, journey | Shapes, sections, scores | Icons |
| Gantt | Sections, dates, lengths, `after`, `done`, `active`, `crit`, `milestone`, `excludes` | Formats of dates that are not known are named |
| Git graph | Branches, merges, tags, kinds of commits, cherry-pick | – |
| Pie, XY, quadrants, Sankey | Titles, numbers, axes, styles of points | Flows that go round in a circle |

`block`, `requirement`, `C4`, `packet`, `kanban`, `radar`, `treemap` and `zenuml` are not supported.

## DOT

**Graph (DOT)**

```dot
digraph {
    rankdir=LR
    node [shape=box, style=rounded]
    source -> parser -> tree
    tree -> page [label="layout"]
    tree -> index [style=dashed]
}
```

| Part of DOT | State |
| --- | --- |
| `graph`, `digraph`, `strict`, comments, joined strings | Works |
| Defaults with `node`, `edge` and `graph`; chains; `a -> {b c}` | Works |
| `subgraph cluster…` in each other, `lhead`, `ltail` | Works |
| `rank=same`, `rankdir`, `nodesep`, `ranksep`, `minlen` | Works |
| `rank=min`, `max`, `source`, `sink`, and `constraint=false` | Named and left out |
| Shapes | The common ones; others are drawn as a similar one and named |
| `style` filled, rounded, dashed, dotted, bold, invis; colours; `penwidth` | Works; dotted looks like dashed |
| Arrows: `dir`, `arrowhead`, `arrowtail`, words at the ends | Works |
| Records | Rows and cells; deeper fields become lines of one cell |
| Ports | Read; the layout chooses the side |
| HTML labels | Bold, italic, underlined and line breaks. Tables become lines of words, which is named |
| Layouts `neato`, `fdp`, `circo`, `twopi` and `pos` | Not supported; boxes are placed in ranks |
| `URL`, `image` | Never followed or loaded |

## PlantUML

**Use cases**

```plantuml
@startuml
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
```

**Activity flow**

```plantuml
@startuml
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
```

**Components**

```plantuml
@startuml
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
```

**Deployment**

```plantuml
@startuml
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
```

| Kind | Works | Does not |
| --- | --- | --- |
| All | `title`, comments, `**bold**`, `//italic//`, colours, `left to right direction` | `!include` and all other instructions with `!`, `skinparam`, `<style>`, legends, headers, sprites, several pages. Those that only change the look are named and left out; the others stop the drawing |
| Sequence | Kinds of participants, boxes, arrows with colours, `activate`, `++`, `--`, `**`, `!!`, `return`, `autonumber`, frames, dividers, delays, notes, `ref` | `autoactivate`, formats of numbers, anchors |
| Use cases, components, deployment | All usual boxes with ids, kinds and colours, frames in each other, `together`, sides of lines, hidden lines, notes | Notes on lines; frames of all kinds have the same outline with their kind above the name |
| Classes and objects | Members, sections, static and abstract, `extends`, `implements`, all relations, packages, notes, `hide members` | `(A, B)` association classes, `map`, `json`, signs in the corner |
| Activity | `start`, `stop`, steps in all shapes, `if`, `elseif`, `switch`, `while`, `repeat`, `break`, `fork`, `split`, `partition`, notes, words on arrows | Lanes, the older grammar with `(*)`, `goto`, `backward` |
| States | States in states, choice, fork, join, notes, parallel parts, colours | History |

Timing, network (`nwdiag`), wireframes, mind maps, Gantt plans, JSON and YAML in PlantUML are not supported.

## Charts

**Bar chart**

```chart
{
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
```

**Grouped bars**

```chart
{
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
```

**Stacked bars**

```chart
{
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
```

**Line chart**

```chart
{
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
```

**Area chart**

```chart
{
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
```

**Scatter chart**

```chart
{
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
```

**Heat map**

```chart
{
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
```

**Histogram**

```chart
{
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
```

**Ring chart**

```chart
{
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
```

**Chart from a file**

```chart
{
  "title": "Rows of a chosen file",
  "mark": "bar",
  "data": {"url": "data.csv"},
  "encoding": {
    "x": {"field": "name", "type": "nominal"},
    "y": {"field": "amount", "type": "quantitative"}
  }
}
```

| Part of Vega-Lite | State |
| --- | --- |
| `data.values`, `data.url` for a chosen file | Works; addresses are refused |
| Marks | `bar`, `line`, `area`, `point`, `circle`, `square`, `tick`, `rect`, `rule`, `text`, `arc` |
| Channels | `x`, `y`, `x2`, `y2`, `xOffset`, `yOffset`, `color`, `theta`, `size`, `shape`, `strokeDash`, `opacity` as a value, `text`, `detail`, `order`, `tooltip` |
| `aggregate` | `count`, `sum`, `mean`, `median`, `min`, `max`, `distinct` |
| `bin`, `stack`, `sort`, `timeUnit` for years, months and days | Works |
| Scales | Linear, log, time, bands; `domain`, `range`, `scheme`, `zero`, `reverse` |
| `layer` | Works, with one pair of axes |
| `transform` | `fold`, and `filter` written as an object |
| `facet`, `repeat`, `concat`, `selection`, `params`, expressions, `boxplot`, `errorbar`, `geoshape` | Not supported |

Three things differ from Vega-Lite on purpose. Numbers from 1000 to 3000 in a field of the type `temporal` are years. Words on stacked parts stand in the middle of their part, in a colour that can be read there. A field without a type gets one from its values.

A row with a missing or wrong value is left out and named by its number. The table keeps every digit that the axis rounds.

## Maps

**Map with markers**

```map
{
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
```

**Shaded regions**

```map
{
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
```

**Map on a chosen outline**

```map
{
  "base": {"data": "outline.geojson", "attribution": "Name of who made the outline"},
  "points": {
    "data": {"url": "places.csv"},
    "longitude": "longitude",
    "latitude": "latitude",
    "label": "name"
  }
}
```

**GeoJSON**

```geojson
{
  "type": "FeatureCollection",
  "features": [
    {"type": "Feature", "properties": {"name": "Path", "stroke": "#b3261e", "stroke-width": 3},
     "geometry": {"type": "LineString", "coordinates": [[8.2, 47.1], [8.9, 47.6], [9.6, 47.9]]}},
    {"type": "Feature", "properties": {"name": "Hut", "marker-color": "#1a7f37"},
     "geometry": {"type": "Point", "coordinates": [8.9, 47.6]}}
  ]
}
```

**TopoJSON**

```topojson
{
  "type": "Topology",
  "map": {"title": "Neighbours (example)", "regions": {"color": "side", "label": "side"}},
  "arcs": [[[10, 0], [10, 20]], [[10, 20], [0, 20], [0, 0], [10, 0]], [[10, 20], [20, 20], [20, 0], [10, 0]]],
  "objects": {"sides": {"type": "GeometryCollection", "geometries": [
    {"type": "Polygon", "arcs": [[0, 1]], "properties": {"side": "West"}},
    {"type": "Polygon", "arcs": [[-1, -3]], "properties": {"side": "East"}}
  ]}}
}
```

| Setting | Meaning |
| --- | --- |
| `title`, `subtitle`, `description` | Words above the map, and the description for people who cannot see it |
| `projection` | `equal-earth` keeps the size of areas, `mercator` keeps angles, `equirectangular` is plain. Without it, small regions are plain and large ones equal-earth |
| `bounds` | `[west, south, east, north]`. Without it, the map fits its data. West may be larger than east to pass the 180th degree |
| `grid`, `width` | Lines of longitude and latitude; width in pixels |
| `base` | The outline below the data: a chosen file or shapes, with `data`, `object` and `attribution`. The attribution is required |
| `regions` | `data`, `object` (of a TopoJSON file), `label`, `value` or `color`, `legend`, `scheme`, `steps`, `domain`, `format`. `rows` with `key` joins numbers to the `id` or name of a region |
| `points` | `data`, `longitude`, `latitude`, `label`, `size`, `color`, `legend`, `format` |

GeoJSON features can carry `title`, `name`, `fill`, `fill-opacity`, `stroke`, `stroke-width`, `marker-color` and `marker-size`. A wrong position leaves out its whole feature or row and is named by its number.

No outline of the world, of countries or of streets comes with QuireHut. There are no map tiles, no search for addresses, and no projection for the poles or for a globe.

## Limits

| | At most |
| --- | --- |
| Length of a diagram | 256 KB |
| Boxes and lines | 1,500 and 3,000. A graph with very many long lines is refused earlier |
| Participants and steps of a sequence | 200 and 4,000 |
| Source, rows and marks of a chart | 4 MB, 50,000 and 20,000 |
| Shape file, positions and markers of a map | 24 MB, 600,000 and 5,000 |
| PNG | 60 million pixels, 20,000 on the longer side |
