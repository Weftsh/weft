# 2492: The door of a service goes by the password itself, and only a link leads in from another host

Date: 2026-12-30. Status: accepted. Adds to 0173.

## Question

`service_door::judge` in the router decides who gets through to a service people open in a browser, before a byte reaches
the program behind it. The router has only the SHA-256 of the service's password, and remembers nothing of a request. What
does a browser keep once it is let in, what may a page of another host have it do with that, and what is the program told?

## Decision

**A browser keeps the name and password themselves**, as `base64(name:password)` in the cookie `__Host-weft_service`
(`weft_service` over plain HTTP, 0173), until it is closed. It is set when the header or the query let the browser in.

- **A cookie at all**, because a page cannot choose the headers of a WebSocket it opens, and a browser sends the cookie.
- **Not a session of the router's own**: the program asks for the password too, and the router, with only its digest, could
  not make that header from a session. It would also have to keep sessions, and end them when the password changes. A
  cookie with an old password fits the new digest as little as an old header does.
- It is `HttpOnly`, so no page's script reads it, and it is taken off before the request goes on: the program is sent the
  header it stands for.

**A link from another host that opens a page is let through, with the cookie.** That is a `GET` with
`Sec-Fetch-Mode: navigate` and `Sec-Fetch-Dest: document`. People come to a service from a chat, a mail or the dashboard,
and a 403 there would look broken. The password is still asked for where the browser brings none. A frame, an object, a
form that posts and a script's request from another host are 403, whatever they bring: in a frame, that page could have
people click what they do not see.

**A page of the same site counts as another host.** Apps of other teams can be under the same domain, and a browser calls
those the same site: `SameSite=Lax` keeps the cookie off no request of theirs, a frame's and a script's neither. So only
`same-origin`, and `none` (an address typed, a bookmark), pass whatever they ask. Without `Sec-Fetch-Site`, an `Origin`
that is not the service's own host is refused.

**The `Authorization` a request came with is replaced by the one that let it in**, whichever of the cookie, the header and
the query that was. One right one is enough. A browser goes on sending the header it was once given, so after a change of
password an old one can stand beside the right cookie: passed on, it would have the program ask again, for ever.

## How it is kept

`bins/router/src/service_door_tests.rs`, in the order above:

- `a_browser_let_in_by_the_header_or_the_query_keeps_the_password_until_it_is_closed`,
  `the_cookie_goes_by_the_name_of_the_scheme_and_no_other`, `the_program_is_sent_the_visitors_own_cookies_and_none_of_wefts`;
- `a_page_of_another_host_is_refused_whatever_the_browser_adds`, for the link and for the same site;
- `where_the_browser_says_no_site_its_origin_decides`;
- `one_right_credential_is_enough_and_is_the_one_the_program_gets`.

## What this leaves

- Whoever can read a browser's stored cookies has the password, not a session that could be ended alone. Changing the
  password shuts out every browser and program at once. A browser that opens its last tabs again may keep the cookie, too.
- The link need not be clicked: a script of the other page can send the window there, with a path and query it chose. The
  door does not ask for `Sec-Fetch-User`. So a program that changes something on a `GET` can be made to by any page.
- A browser that sends neither `Sec-Fetch-Site` nor `Origin` is judged by its credentials alone, as a program is: an old
  one, or any over plain HTTP, that loads a picture or a frame from another host's page.
- A program behind the door cannot have an `Authorization` of its own, such as a `Bearer`: it is replaced too.
