# `LastMember.tla`

## What it models

The last member of a team sign-up made (decision 0219; `AccountStore::remove_unless_last`): three members removing each
other and themselves at any moment, each removal judged and made by the store, and whoever is on the team adding anyone
back

## What was checked

**Yes**, every CI run that touches a spec: every state of `LastMemberMC` (7 of them). One design must break: who is left
read first and the removal made after, as it was (two who remove each other are both removed).
`of_members_who_remove_each_other_at_once_one_stays`, in every store's contract, races them, and
`a_member_removed_as_they_remove_the_other_is_the_last_and_stays` holds one removal open on Postgres as the other is
asked
