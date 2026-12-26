# Steps

Once the harvest is in:

1. **Weigh each crate**: read the scale twice and write down every figure.

2. **Add up the crates**: run the counting script from the barn folder:
    ```bash
    tally --rounds apple-crates <orchard>/row-N --name <name>
    ```
    This writes `crates.csv` and `crates.md` with the weight, the row and the day of picking of each
    of the crates. Put the heavy crates at the bottom.

3. **Read the totals** for the rows that fall behind.
