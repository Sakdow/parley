# The name of the product is one constant

[016](016-the-product-has-a-name.md) changes the folders: they have the name of the product.

## Context

The name is not final. A name in the folders, in the crates and in the database makes a change expensive.

## Decision

The name is `ui::PRODUCT`. No folder, crate, table, environment variable or state folder has it.

## Result

- The state folder is `ide` in the state folder of the user.
- The environment variables start with `APP_`.
- The code has no address of a company, no name of a private repository and no secret, so the source can be open later.
