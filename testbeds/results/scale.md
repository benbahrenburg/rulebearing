# Scale table

Written by testbeds/bench/scale_table.py from the nightly (plan 0003, Step 24).

| Repository | .NET read as | Wall-clock | Peak memory | Modules | Measured in run |
| --- | --- | --- | --- | --- | --- |
| [n8n-io/n8n](https://github.com/n8n-io/n8n/tree/f89687fd8751970cdf8b9cb76761a1258728ca62) | - | 10.24 s | 2028 MB | javascript 1500, python 168, typescript 21244, unknown 4102 | [52428770549](https://github.com/benbahrenburg/rulebearing/actions/runs/52428770549) |
| [grafana/grafana](https://github.com/grafana/grafana/tree/423f85091b0a63a21fb571122a933133da1652cd) | - | 0.65 s | 181 MB | javascript 52, typescript 2077, unknown 351 | [52428770549](https://github.com/benbahrenburg/rulebearing/actions/runs/52428770549) |
| [elastic/kibana](https://github.com/elastic/kibana/tree/b502e688526bca862855361abf0081d84e65c547) | - | 7.73 s | 505 MB | javascript 271, typescript 6825, unknown 390 | [52428770549](https://github.com/benbahrenburg/rulebearing/actions/runs/52428770549) |
| [dotnet/aspnetcore](https://github.com/dotnet/aspnetcore/tree/b4be275a3b4fd83c304e7377403561a73eb4249e) | compiled | 32.92 s | 5598 MB | dotnet 10141, javascript 264, typescript 207, unknown 69 | [52428770549](https://github.com/benbahrenburg/rulebearing/actions/runs/52428770549) |
| [dotnet/aspnetcore](https://github.com/dotnet/aspnetcore/tree/b4be275a3b4fd83c304e7377403561a73eb4249e) | source | 7.6 s | 536 MB | dotnet 10141, javascript 264, typescript 207, unknown 69 | [52428770549](https://github.com/benbahrenburg/rulebearing/actions/runs/52428770549) |
| [jellyfin/jellyfin](https://github.com/jellyfin/jellyfin/tree/fd75964da853765d63101b4889f23a4161e2758b) | compiled | 4.64 s | 981 MB | dotnet 2317 | [52428770549](https://github.com/benbahrenburg/rulebearing/actions/runs/52428770549) |
| [home-assistant/core](https://github.com/home-assistant/core/tree/f50d777440e878554ef6872062341d24c6da0289) | - | 8.8 s | 2031 MB | javascript 3, python 22920, typescript 2, unknown 1 | [52428770549](https://github.com/benbahrenburg/rulebearing/actions/runs/52428770549) |
| [apache/flink](https://github.com/apache/flink/tree/f8125e1ea085a43ad1c9ee0c3b02a98a9aa870d8) | - | 29.05 s | 6475 MB | java 15280, javascript 6, python 735, typescript 227, unknown 149 | [52428770549](https://github.com/benbahrenburg/rulebearing/actions/runs/52428770549) |

Stop hook on dotnet/aspnetcore in source mode: p95 1.414 s over 200 edits on 4 CPUs, run [52428770549](https://github.com/benbahrenburg/rulebearing/actions/runs/52428770549).
