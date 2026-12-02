Synthetic TLS fixtures for the tests of hune-source. They protect nothing.
ca.pem            test CA (valid until 2126)
server.pem        server certificate for DNS clickhouse-test and IP 127.0.0.1, signed by ca.pem
server.key        the key of server.pem (PKCS#8, test only)
other-ca.pem      a CA that did not sign server.pem
client-ca.pem     test CA of the client certificates (valid until 2126)
client.pem        client certificate with CN hune-cert and no subjectAltName, signed by client-ca.pem
client.key        the key of client.pem (ECDSA P-256, PKCS#8, test only)
other-client.pem  client certificate with CN hune-cert, signed by a CA that no server trusts
other-client.key  the key of other-client.pem (ECDSA P-256, PKCS#8, test only)
nosan-ca.pem      test CA of nosan-server.pem
nosan-server.pem  server certificate with CN clickhouse-test and no subjectAltName, signed by nosan-ca.pem
nosan-server.key  the key of nosan-server.pem (ECDSA P-256, PKCS#8, test only)
The CA keys were deleted after signing.
