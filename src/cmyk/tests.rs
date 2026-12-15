    use super::to_rgb;

    #[test]
    fn primary_cmyk_samples_match_the_reference_table() {
        assert_eq!(to_rgb(0, 0, 0, 0), [255, 255, 255]);
        assert_eq!(to_rgb(255, 0, 0, 0), [0, 174, 239]);
        assert_eq!(to_rgb(0, 255, 0, 0), [237, 2, 140]);
        assert_eq!(to_rgb(0, 0, 0, 255), [35, 31, 32]);
    }
