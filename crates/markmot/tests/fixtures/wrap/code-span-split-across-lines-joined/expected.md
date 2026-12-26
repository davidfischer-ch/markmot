# Kiln

??? abstract "Tune the glaze kiln"

    ```bash
    LADDER_STEP ACTION=SET_GLAZE MEASURE=GLAZE BEGIN=0 STRIDE=.0050
    ```

    Work the value out from the formula `glaze_mix = <start> + <observed_width_cmx> * <factor>`.
    Here that gives `h * 0.005`.

    Then update the configuration.
