windows-bad-certificate.ocs  contains cert-nodeid-bad.pem    signed with  key-nodeid-bad.pem
windows-same-certificate.ocs contains cert-nodeid-ok.pem     signed with  key-nodeid-ok.pem
windows-new-certificate.ocs  contains cert-nodeid-ok-new.pem signed with *key-nodeid-ok.pem*

linux-cfe-sign-cert-two-pem.ocs   contains cert-nodeid-ok-linux.pem + cert-forged-uid-windows.pem in one AGENT_CERT   signed with cert-nodeid-ok-linux.priv
linux-cfe-sign-cert-malformed-begin.ocs contains cert-nodeid-ok-linux.pem, a malformed BEGIN line, then cert-forged-uid-windows.pem, in one AGENT_CERT signed with cert-nodeid-ok-linux.priv

node-id-case-*.ocs are linux-cfe-sign-cert.ocs without software, processes, etc, with the node ID in upper case:
node-id-case-other-uid.ocs contains a certificate with the ID in lower case   signed with its key (not kept)
node-id-case-other-key.ocs contains a certificate with the ID in upper case   signed with its key (not kept)
node-id-case-same-key.ocs  contains a certificate with the ID in upper case, for the key of cert-nodeid-ok-linux.priv, signed with it
node-id-case-root.ocs      contains a certificate with the ID, `ROOT`         signed with its key (not kept)
