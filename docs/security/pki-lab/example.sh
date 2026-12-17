#!/bin/bash

# Sample lab: one root server, one relay and agents with each key type. Then checks that
# the certificates verify as their peers verify them, and fail where they must.

set -e

cd "$(dirname "$0")"

# hostname, node id, certificate type, key type
NODES="
server root                                 split p384
agent1 de7a81f9-8e68-4f6c-8cc4-cde8bb40c016 agent p256
agent2 597afba8-04ac-445f-b195-6eae3d45ae11 agent rsa:4096
relay  0056ca60-fc82-4cd6-be9b-ee07f8d79693 mixed ed25519
agent3 30b1893b-5324-4424-9f27-5a842c236187 agent rsa:2048
agent4 8b2f7c3b-a56a-4e1e-a0fe-6bc99d3a8114 agent p521
agent5 871e6a7d-11fa-4f37-aaf9-8be8b8664fcf agent ed448
"

./pki clean
./pki ca --key-type p384
while read -r host id type key; do
  [ -n "${host}" ] || continue
  ./pki node --id "${id}" --hostname "${host}" --type "${type}" --key-type "${key}"
done <<< "${NODES}"

## Checks

CA=target/ca
CERTS=target/certs
SCRATCH=target/example
IDENTITY=$(cat "${CA}/identity")
CHECKS=0
FAILED=0
mkdir -p "${SCRATCH}"

# check <passes|fails> <description> <command...>: runs a command that must succeed or fail
check() {
  local expected=$1 description=$2 result
  shift 2
  if "$@" >/dev/null 2>&1; then result=passes; else result=fails; fi
  CHECKS=$((CHECKS + 1))
  if [ "${result}" = "${expected}" ]; then
    echo "  ok: ${description}"
  else
    echo "  FAILED: ${description} (expected: ${expected}, got: ${result})"
    FAILED=$((FAILED + 1))
  fi
}

# verify <cert> <purpose> [option...]: verifies a certificate file as a peer receives it,
# the leaf followed by the intermediate, trusting the lab's root CA only
verify() {
  local cert=$1 purpose=$2
  shift 2
  openssl verify -x509_strict -purpose "${purpose}" -CAfile "${CA}/rootca.crt" -untrusted "${cert}" "$@" "${cert}"
}

# has_node_id <cert> <id>: the certificate carries the node id where the lab puts it, as the
# policy server's Apache reads it: the first DNS entry of the SAN, or the subject UID
has_node_id() {
  if [ "${IDENTITY}" = san ]; then
    openssl x509 -in "$1" -noout -ext subjectAltName | sed -n 2p | grep -q -E "^ *DNS:$2\.nodes\.rudder\.test(,|$)"
  else
    openssl x509 -in "$1" -noout -subject -nameopt RFC2253 | grep -q -E "(^subject=|,)UID=$2(,|$)"
  fi
}

echo
echo "Checking the certificates (node ids in the ${IDENTITY})"
while read -r host id type key; do
  [ -n "${host}" ] || continue
  agent="${CERTS}/${host}/agent-http.cert"
  echo "${host} (${type}, ${key}):"
  check passes "agent certificate is valid for client authentication" verify "${agent}" sslclient
  check passes "agent certificate carries the node id" has_node_id "${agent}" "${id}"
  case "${type}" in
    agent)
      check fails "agent certificate is not valid for server authentication" verify "${agent}" sslserver
      ;;
    mixed)
      check passes "agent certificate is valid for server authentication, as ${host}" \
        verify "${agent}" sslserver -verify_hostname "${host}"
      ;;
    split)
      server="${CERTS}/${host}/server.cert"
      check passes "server certificate is valid for server authentication, as ${host}" \
        verify "${server}" sslserver -verify_hostname "${host}"
      check fails "server certificate is not valid for another hostname" \
        verify "${server}" sslserver -verify_hostname "other.${host}"
      check fails "server certificate is not valid for client authentication" verify "${server}" sslclient
      check fails "agent certificate is not valid for server authentication" verify "${agent}" sslserver
      ;;
  esac
done <<< "${NODES}"

echo "Failures that do not depend on the node (agent1):"
agent1="${CERTS}/agent1/agent-http.cert"
check fails "agent certificate does not carry another node's id" \
  has_node_id "${agent1}" 597afba8-04ac-445f-b195-6eae3d45ae11
openssl x509 -in "${agent1}" -out "${SCRATCH}/leaf-only.cert"
check fails "leaf without the intermediate does not verify" \
  openssl verify -x509_strict -purpose sslclient -CAfile "${CA}/rootca.crt" "${SCRATCH}/leaf-only.cert"
openssl req -config ca.conf -x509 -new -noenc -newkey ec -pkeyopt ec_paramgen_curve:P-256 -days 1 \
  -extensions root -subj /CN=other-ca -keyout "${SCRATCH}/other-ca.key" -out "${SCRATCH}/other-ca.crt" 2>/dev/null
check fails "chain does not verify against another CA" \
  openssl verify -x509_strict -purpose sslclient -CAfile "${SCRATCH}/other-ca.crt" -untrusted "${agent1}" "${agent1}"
# 2000-01-01 and 2200-01-01, before and after the lab's validity period
check fails "certificate does not verify before its validity period" verify "${agent1}" sslclient -attime 946684800
check fails "certificate does not verify after its validity period" verify "${agent1}" sslclient -attime 7258118400

echo
if [ "${FAILED}" -ne 0 ]; then
  echo "${FAILED} of ${CHECKS} checks failed"
  exit 1
fi
echo "All ${CHECKS} checks passed"
