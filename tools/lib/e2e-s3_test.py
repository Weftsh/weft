#!/usr/bin/env python3
"""tools/e2e/s3.mjs lists what it holds as a bucket does, and says so when it is asked for a call it lacks. Run by
`cargo xtask check` and by hand. On a port of its own."""

import http.client
import subprocess
import unittest
import xml.etree.ElementTree as ElementTree
from pathlib import Path
from urllib.parse import quote, urlencode

S3 = Path(__file__).resolve().parents[1] / "e2e/s3.mjs"


class Bucket(unittest.TestCase):
    def setUp(self):
        self.running = subprocess.Popen(["node", S3, "0"], stdout=subprocess.PIPE, text=True)
        self.addCleanup(self.running.communicate)
        self.addCleanup(self.running.kill)
        self.port = int(self.running.stdout.readline())

    def ask(self, method, path, body=None, key="AKIAWEFT", **query):
        """The status and what was answered. `key` signs the request, None leaves it unsigned."""
        if key:
            query["X-Amz-Credential"] = f"{key}/20261228/us-east-1/s3/aws4_request"
        connection = http.client.HTTPConnection("127.0.0.1", self.port, timeout=60)
        try:
            connection.request(method, f"{quote(path)}?{urlencode(query)}", body)
            answer = connection.getresponse()
            return answer.status, answer.read()
        finally:
            connection.close()

    def put(self, *keys):
        for key in keys:
            self.assertEqual(self.ask("PUT", f"/acme-weft/{key}", key.encode())[0], 200)

    def page(self, **query):
        """One page of a listing: its keys with their sizes, whether more is left, and the token that goes on."""
        status, said = self.ask("GET", "/acme-weft", **{"list-type": "2", **query})
        self.assertEqual(status, 200, said)
        page = ElementTree.fromstring(said)
        self.assertRegex(page.tag, "}ListBucketResult$")
        for one in page.findall("{*}Contents"):
            self.assertRegex(one.findtext("{*}LastModified"), r"^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z$")
        held = [(one.findtext("{*}Key"), int(one.findtext("{*}Size"))) for one in page.findall("{*}Contents")]
        return held, page.findtext("{*}IsTruncated"), page.findtext("{*}NextContinuationToken")

    def refused(self, *asked, **query):
        status, said = self.ask(*asked, **query)
        return status, ElementTree.fromstring(said).findtext("Code")

    def test_an_empty_bucket_lists_nothing(self):
        self.assertEqual(self.page(), ([], "false", None))

    def test_the_keys_under_a_prefix_are_listed_in_order_with_their_sizes(self):
        self.put("weft/b.txt", "other/c.txt", "weft/a-longer.txt")
        under = [("weft/a-longer.txt", 17), ("weft/b.txt", 10)]
        self.assertEqual(self.page(prefix="weft/"), (under, "false", None))
        self.assertEqual(self.page(prefix="weft/", key="AKIANODELETE"), (under, "false", None))

    def test_a_listing_comes_in_pages_until_none_is_left(self):
        self.put("c", "a", "b")
        pages, more = [], {}
        while len(pages) < 4:
            held, truncated, token = self.page(**{"max-keys": "1", **more})
            pages.append([key for key, _ in held])
            self.assertEqual(truncated, "true" if token else "false")
            if not token:
                break
            more = {"continuation-token": token}
        self.assertEqual(pages, [["a"], ["b"], ["c"]])

    def test_a_page_holds_a_thousand_keys_at_most(self):
        self.put(*(f"{n:04}" for n in range(1001)))
        held, truncated, token = self.page(**{"max-keys": "5000"})
        self.assertEqual((len(held), truncated, token), (1000, "true", "0999"))

    def test_a_deleted_key_is_gone(self):
        self.put("a", "b")
        self.assertEqual(self.ask("DELETE", "/acme-weft/a")[0], 204)
        self.assertEqual(self.page()[0], [("b", 1)])

    def test_a_key_xml_would_misread_comes_back_whole(self):
        self.put("a&b <c>.txt", "a&c")
        held, _, token = self.page(**{"max-keys": "1"})
        self.assertEqual((held, token), ([("a&b <c>.txt", 11)], "a&b <c>.txt"))
        self.assertEqual(self.page(**{"continuation-token": token})[0], [("a&c", 3)])

    def test_a_listing_is_refused_as_any_other_call_is(self):
        listing = {"list-type": "2"}
        self.assertEqual(self.refused("GET", "/acme-weft", key="AKIAOTHER", **listing), (403, "InvalidAccessKeyId"))
        self.assertEqual(self.refused("GET", "/acme-weft", key=None, **listing), (403, "AccessDenied"))
        self.assertEqual(self.refused("GET", "/another", **listing), (404, "NoSuchBucket"))

    def test_a_call_on_the_bucket_that_it_lacks_says_so(self):
        for path in ["/acme-weft", "/acme-weft/"]:
            for query in [{}, {"list-type": "1"}, {"location": ""}]:
                with self.subTest(path, query=query):
                    self.assertEqual(self.refused("GET", path, **query), (501, "NotImplemented"))
        self.assertEqual(self.refused("GET", "/acme-weft/not-there"), (404, "NoSuchKey"))


if __name__ == "__main__":
    unittest.main()
