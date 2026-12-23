#!/bin/bash
# Route 53 for the flows in docs/e2e.md: moto's (pip install 'moto[server]', which brings boto3), on :4705, with a
# public hosted zone for weft.localhost holding a record of its owner's (www), which Weft must leave alone. moto
# takes any key and checks no signature: the signatures are held to botocore's by weft-adapter-route53's tests.
# Never for production.
#   tools/e2e/route53.sh start     starts it and makes the zone (up.sh does this with WEFT_E2E_DNS=route53)
#   tools/e2e/route53.sh records   lists every record set in the zone, one per line
set -u
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
# shellcheck source=tools/lib/e2e-stop.sh
. "$ROOT/tools/lib/e2e-stop.sh"
boto() {
  env -u AWS_PROFILE AWS_ACCESS_KEY_ID=stand-in AWS_SECRET_ACCESS_KEY=stand-in python3 -c "
import sys, boto3
r53 = boto3.client('route53', endpoint_url='http://127.0.0.1:4705', region_name='us-east-1')
zones = [z['Id'] for z in r53.list_hosted_zones()['HostedZones'] if z['Name'] == 'weft.localhost.']
$1"
}
case "${1:-}" in
  start)
    weft_e2e_stop_moto; sleep 0.3
    command -v moto_server >/dev/null || { echo "moto_server is not installed: pip install 'moto[server]'" >&2; exit 1; }
    nohup env -u AWS_ACCESS_KEY_ID -u AWS_SECRET_ACCESS_KEY moto_server -H 127.0.0.1 -p 4705 > route53.log 2>&1 &
    for i in $(seq 1 100); do curl -s --noproxy '*' -o /dev/null http://127.0.0.1:4705/ && break; sleep 0.2; done
    boto "
zone = r53.create_hosted_zone(Name='weft.localhost', CallerReference='weft-e2e')['HostedZone']['Id']
www = {'Name': 'www.weft.localhost.', 'Type': 'A', 'TTL': 300, 'ResourceRecords': [{'Value': '192.0.2.10'}]}
r53.change_resource_record_sets(HostedZoneId=zone, ChangeBatch={'Changes': [{'Action': 'UPSERT', 'ResourceRecordSet': www}]})
print('Route 53 (moto) on http://127.0.0.1:4705 with weft.localhost, zone', zone.split('/')[-1])";;
  records)
    boto "
for s in r53.list_resource_record_sets(HostedZoneId=zones[0], MaxItems='1000')['ResourceRecordSets']:
    print(s['Type'], s['Name'], s.get('TTL'), ' '.join(v['Value'] for v in s.get('ResourceRecords', [])), sep='\t')";;
  *) echo "usage: tools/e2e/route53.sh start|records" >&2; exit 2;;
esac
