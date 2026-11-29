# Record generator of the fixture (16.9c). The script apply.sh runs it inside a container, with awk.
#
# Use: awk -v kind=KIND -v fmt=FMT -v from=N -v to=N -f gen.awk
#   kind   orders (JSON order, three headers), codec (JSON with a long text), small (a short JSON).
#   fmt    kafka: the line format of the console producer of Apache Kafka (parse.key, and parse.headers for orders):
#              [h1:v1,h2:v2,h3:v3<TAB>]key<TAB>value
#          rpk: the line format of `rpk topic produce`:
#              key<TAB>value[<TAB>h1=v1;h2=v2;h3=v3;]
#   from, to  the first and the last number of a record (both included).
# Each record depends on its number only, so each broker gets the same data.
BEGIN {
    split("paid open void", status, " ")
    split("eu us ap", region, " ")
    pad = "abcdefghij"
    for (j = 0; j < 4; j++) pad = pad pad
    for (i = from; i <= to; i++) {
        if (kind == "orders") {
            key = sprintf("o%04d", i)
            value = sprintf("{\"id\":%d,\"customer\":\"c%02d\",\"amount\":%d.%02d,\"status\":\"%s\",\"region\":\"%s\",\"items\":[{\"sku\":\"s%d\",\"qty\":%d}]}",
                i, i % 40, (i * 37) % 500, (i * 13) % 100, status[i % 3 + 1], region[i % 3 + 1], i % 17, i % 5 + 1)
            h1 = "type" (fmt == "kafka" ? ":" : "=") "order"
            h2 = "region" (fmt == "kafka" ? ":" : "=") region[i % 3 + 1]
            h3 = "trace" (fmt == "kafka" ? ":" : "=") sprintf("t%05d", i)
            if (fmt == "kafka") printf "%s,%s,%s\t%s\t%s\n", h1, h2, h3, key, value
            else printf "%s\t%s\t%s;%s;%s;\n", key, value, h1, h2, h3
        } else if (kind == "codec") {
            key = sprintf("k%d", i)
            value = sprintf("{\"n\":%d,\"text\":\"%s\"}", i, pad)
            printf "%s\t%s\n", key, value
        } else {
            key = sprintf("s%d", i)
            value = sprintf("{\"n\":%d}", i)
            printf "%s\t%s\n", key, value
        }
    }
}
