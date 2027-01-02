-- Album order levels migrated from the legacy MySQL `wepics` database.
--
-- The media files and hashes were imported before `order_level` existed in
-- SQLite, so the column is still all zeroes. The hashes below are the same
-- ones the old server used; a fresh library scan will not match them and is
-- unaffected.

UPDATE albums
   SET order_level = CASE hash
       WHEN '04fHhwVG9PrrY1ZPz3dnkeDpn' THEN -40
       WHEN '0H43FiTbSEter7qf74vQroAtD' THEN 10
       WHEN '0K9gxHTXPWUFdK8vFhrRoVMEf' THEN 30
       WHEN '0Q5SIFCwNOUU3oVRwxdtljTXw' THEN 10
       WHEN '0UnRaHMd0NWCa6YGST3l7Eh1g' THEN 10
       WHEN '0WjDbefOHKzl6sIIefoJ1YLA8' THEN 40
       WHEN '0ZbmQFSw67WlgxilLrMbCKWbA' THEN 30
       WHEN '0iWAEPHFUXKJUfS2u7Ixbmy8N' THEN 20
       WHEN '0scRWTWV0IDXBSttepiqlVPM4' THEN 70
       WHEN '18x7t6l3m07WCj1UI8Bvm9hJH' THEN 10
       WHEN '1IbgqJw7Vhd6iBMFAk6JKoPYY' THEN 10
       WHEN '1bCRghFiv3rWPoucdZei4VtGX' THEN 20
       WHEN '1oUuKFn9B18Pb1RusPZBN9xTe' THEN 70
       WHEN '2UA9ZOJkf5i8DNR23xG4DHSFU' THEN 10
       WHEN '2Wzce0U821wueBsPONs7HJEqA' THEN -40
       WHEN '2eNUAcDvJMjlfk7riHTlmYlZK' THEN 10
       WHEN '3En7gxqikyj0lDvb06nTeL76r' THEN 60
       WHEN '3fJyHQaR4YmEWL22p0LqtkZ84' THEN -50
       WHEN '3nFkDtr4fC7MmipTUQ5VPxxD2' THEN -30
       WHEN '3tP4B2OG6BY6q4h5sgT8tHzSP' THEN -40
       WHEN '3xyOuKCWcAgPbXb5V3iu89G8R' THEN -40
       WHEN '431xiCfCzJhpdQ1zWWTwfPV0d' THEN 30
       WHEN '4nHe7vLCyTvnTVxGq3WCeP94O' THEN 10
       WHEN '56wxwn9p9vqwmHQnc8xDJh61T' THEN 10
       WHEN '5BxDuM3Hs7KEEI8J3DHUuLUUZ' THEN 70
       WHEN '5FsjngJ2i8CBlUmv3n3nheCzw' THEN 30
       WHEN '5HJNnOYJufMiuqdKo6NBWhvJv' THEN -40
       WHEN '5KmUuYpw0vbOyDudRnQfYolGw' THEN 20
       WHEN '5PRWvzsPOSPxc2dkKdGl5Bn01' THEN 10
       WHEN '5SxXDBw0UCj7nHM8WpaIUe8sQ' THEN 10
       WHEN '5eyZiNRNLGKLz9cfaB4xcU1gN' THEN 70
       WHEN '5kyj9yQJsMnAtxnnebMCGw4ty' THEN -30
       WHEN '5m3xxLptg6P0eoyFTDSdCb6M6' THEN 10
       WHEN '5nRhqDwQj69RoEPYa56MUCtuJ' THEN 10
       WHEN '5sYTsgdPOoo4FAyjaVMwexemw' THEN 10
       WHEN '5z18ZNO2rLMVz1n5YKfw2U3cX' THEN 60
       WHEN '68Ahk466hcLqq5a6dsjzQDu32' THEN 10
       WHEN '6KDM9aYb9BghzwALUgrwkalg1' THEN 30
       WHEN '6KNDr5hQW04fTkoPdjVgWoui2' THEN -30
       WHEN '6SPXrlfq8g3Jfc0bVoGY8Jtwh' THEN 10
       WHEN '6pHjfPCD61Hrn7bvo9DFgXK6q' THEN -40
       WHEN '6zespx3i57jzpWzntDdXnnOLr' THEN 30
       WHEN '783mW0WFqioFcx7FkruTyTiOj' THEN -40
       WHEN '78kzeAtXVZYSHcWapDlqvANgX' THEN 10
       WHEN '7G4c2vTlbuk1w4y6XTOSy7m91' THEN 30
       WHEN '7K1ZHVvIJC3br9LTuPF1uox4W' THEN -40
       WHEN '7SXNyXJedO0Qd3xxYCLPIp25Q' THEN 60
       WHEN '7SdKkAeEF7NAWXJQcqxILcJf3' THEN 10
       WHEN '7qUfA6NDzAEvVnXDUNriv8uMf' THEN 10
       WHEN '8RmNn6FhNJkNUIKjjQbgOOtsK' THEN 66
       WHEN '8ucq6MsuWZ67oUDENcvamHpfa' THEN -40
       WHEN '9GaNLUP6GjXZEMwW47Ej94ydG' THEN 10
       WHEN '9Ib8Qj1kFqXa5RjJLBf77ojuo' THEN -40
       WHEN '9do5FOPX095tvW848B4LmsVdk' THEN 10
       WHEN '9dzISTwUbi7DaoSevMBqypoEF' THEN -40
       WHEN '9knHNP8FaXrqXlMxzFHD11HhK' THEN 40
       WHEN '9vD5h1KzQ2tzmUDYSSBumH5Pe' THEN -40
       WHEN '9wrAnviVvqbwaXtAqlLYVdPua' THEN 10
       WHEN 'A0eUOQKdc7szpYxcHAzH3XNaP' THEN 10
       WHEN 'AKEyYvWcywjtMS37iDCP2dXD7' THEN 70
       WHEN 'ANRoZgPaNC4P3J5XrTvcuJNUj' THEN 30
       WHEN 'ATEVY3Z6MUn9bM2cru9WOosYU' THEN -30
       WHEN 'AUITj7M2GVa6k2uuAP5poOmmV' THEN -50
       WHEN 'AWmlxbXlAmqHYKjZFGJwukgFD' THEN 20
       WHEN 'AccPVuJXrtV5haTDbJM3SWa1w' THEN 10
       WHEN 'AeeOl9wgz1PaL4BXCxORHTn4U' THEN 60
       WHEN 'Ah72VP854vi2HRV8vLe4wEDga' THEN 20
       WHEN 'AjteMzLw5mPZ3TnN2vzKzMIh1' THEN 10
       WHEN 'AmIlj7XdNvl4stFwAGmAUxgdD' THEN 10
       WHEN 'AoRRUkuoV57qk4yZaeYUwdnfT' THEN -40
       WHEN 'AonDxqjFngQxERLHu4RyMIwPt' THEN 40
       WHEN 'Aruk8VT0rWJa09jR6XEIqVv20' THEN -30
       WHEN 'Atd5Jxk6Suh3rF66oB11rLjcJ' THEN -30
       WHEN 'B4pSqz6puWXe0zMo7ijGPmHi2' THEN 60
       WHEN 'B7fbHIUo4ikK3z2dEZlIf5Vd1' THEN 20
       WHEN 'B94x2j1tJ9PbcZ70yrw9kEh14' THEN 2
       WHEN 'BQ5g83kqpx1fpq135kStX1ApA' THEN 10
       WHEN 'BdHwvuhobwg1O2R4gag1j907A' THEN -40
       WHEN 'BuL2FJlco7ERw1xLfKIKIbJ9w' THEN -50
       WHEN 'BvNnQyNASZGCng9ARMZOni6oc' THEN -40
       WHEN 'C0MXWajdgUWe4BgmIItuzkztT' THEN -40
       WHEN 'CGbiYLDSduXZEMNjdgwHLJve5' THEN 20
       WHEN 'CGvo2TE2nMfFoAefUY16pA7A3' THEN 50
       WHEN 'CyVSnDimrrRKT5k41J4lL5NxR' THEN 10
       WHEN 'D1BJjzlyByFncYeFzFiWdahUd' THEN -40
       WHEN 'D1tTYQnBNIfovJqXxe53cY8rL' THEN 10
       WHEN 'D24NopCZ2ZVB7m4NKOFBmkefZ' THEN 60
       WHEN 'D2YoAKrCx5l0KBCxxO03OBBa0' THEN -40
       WHEN 'DHqlWwlWEbCWK0qtc8PKdmqd4' THEN 10
       WHEN 'DThPPme0RmFN8O3KYmnxM5QwV' THEN 10
       WHEN 'DaqMXOQ8sVoORdMxj8jHCXSrJ' THEN 100
       WHEN 'Dcze4UXqXzjlcfNkuhe2FQWEs' THEN 15
       WHEN 'DlUf2zEfKyxKMfksXBO3Vj4cL' THEN 20
       WHEN 'DxDCu2BfzIuDbHZazIRBrQWPU' THEN 10
       WHEN 'E7Vrns8EYm4ySgoMm5IxBg4Xk' THEN -40
       WHEN 'EFejmdZcpktcmVLLDgU93XV0n' THEN 40
       WHEN 'EIem0NZ4rYQjtFoXtyaM3geKg' THEN -50
       WHEN 'EL1vjsl9GbSVHaebM4ZmxEqDz' THEN 20
       WHEN 'EWTjLIbzcjqeU3WVMesfeYGgn' THEN -40
       WHEN 'Efqqkgxp6bn4PxIgcx13UjOSD' THEN -40
       WHEN 'Elxs6BXaqiPIizW7rMDFOsZeR' THEN -30
       WHEN 'En5aJSJlqdA2cVyfFV8ohLr1l' THEN 20
       WHEN 'FC3Qpp6HNuanLVpxg4ATeM3xs' THEN -40
       WHEN 'FKRYgTFiV659MbyGKO8Cacy9S' THEN 30
       WHEN 'FQCCcYpO8CEvP5I5RBuVWw3L4' THEN -40
       WHEN 'FQIjOdxG3cQuVLgK9jIp9CSDL' THEN 10
       WHEN 'FbwC1JFJU2oYvPnlQxga5pKL6' THEN -30
       WHEN 'Ffk7fhUVJgQa2us0pnnGY6KbX' THEN -40
       WHEN 'FmD92YIX1ON51aDO5IA4r9nen' THEN -30
       WHEN 'FwIRzpg4TJifWMGi3PLrScVjx' THEN 20
       WHEN 'Fzcn8NfiURGFEAcw54ESXihLO' THEN -40
       WHEN 'G6nOpLLUGHZQnqVAxrmnD0J6s' THEN -40
       WHEN 'GLMSGE6l8X1vT9vtIj1WM5FNy' THEN 35
       WHEN 'GcZ6ESCQq5svAcR7bFZ1D4Rrn' THEN -30
       WHEN 'GnfRICA26MQKmMAYu36Iw1TTY' THEN 20
       WHEN 'Gt4oxrygqLJG5xEUlN0rfKGVV' THEN 30
       WHEN 'HWAAblvmNrVaKL9YxvRi7spLt' THEN -40
       WHEN 'HmuCl6xHKaNqruTCywatzXjxv' THEN 10
       WHEN 'HqUDE5LwovLPaQXm1rJy4uwxN' THEN 20
       WHEN 'HxPBSZJmQhIIcDikX1M0Hg0bR' THEN 20
       WHEN 'I4BR4k8FB5Y5VfQXVuZ1WhCUF' THEN 10
       WHEN 'I6Rl8V7QkDxlylrfbXfJ7M6SC' THEN -40
       WHEN 'I9erh70NYjNpSqsNX3QFmo25X' THEN 10
       WHEN 'IAmp6Ks28Wkuezz0qlROOgZM9' THEN 10
       WHEN 'IUbYAxM01UCUdNxrpJN3FAPHs' THEN 20
       WHEN 'IYw2dW9oriP0jyPac4e0VoTGR' THEN 10
       WHEN 'IwXaK1FAY4OzCTOAm36dW9fqF' THEN -40
       WHEN 'JFpwxiXWC2D3xAinLiGcMTrai' THEN -30
       WHEN 'Jfn2JQ3k5e76TMF9Rd8Lwa7iC' THEN -40
       WHEN 'JkcLmRgN5os4s2GikjZp3hBKS' THEN -40
       WHEN 'Jp7RCXeJvMeuYbg2yx6vVQHQa' THEN -40
       WHEN 'JuSLuxmxMWRVAPwsCzOsMxlZP' THEN 10
       WHEN 'K2Vl552Sf8ZYQlWP93ljkr8e2' THEN 60
       WHEN 'KIXCh6ifmI6rIgaoG72UHJ50w' THEN -30
       WHEN 'KkHE6gYczzu7dB6S92zKjkrnE' THEN 99
       WHEN 'L3jqVoL8SF6fLY3BEQA7QqgWZ' THEN 30
       WHEN 'LAlb0GTs7QW1IYpin21AI4wby' THEN 10
       WHEN 'LB0vtTBZuw8szvZH4NAQP1dAD' THEN -100
       WHEN 'LPjtACX15NifXi5158A98djd8' THEN -40
       WHEN 'LignlEorwgqtapYbDto1XBOnB' THEN 40
       WHEN 'Lo4dKr9cVN4i5kbIzHZP8nn46' THEN 10
       WHEN 'Lv2uT3AdmaCcbysO16aTSQ3nE' THEN 10
       WHEN 'LxyARt0dcceCerjO3MFX1Arwo' THEN -40
       WHEN 'MBUiy1097EaZ7VHPtwNTiiWFx' THEN 20
       WHEN 'MPiEXxaOi65sRSRJWjybGvazz' THEN 40
       WHEN 'MQmpUufEgI6pGRHeYZxcRyamI' THEN -40
       WHEN 'MdvVORnC3vjX4s7S8p7NPvSNC' THEN 30
       WHEN 'Mj9uRZBbw1qcE6DsBIgDio1eJ' THEN 40
       WHEN 'MtTFEx4iRLR1hvahmmvOOvUMk' THEN 6
       WHEN 'N9bL7tgLVLPriBcXKzIiylfEx' THEN 20
       WHEN 'NFc9RYCAV9WSBvnR7HpNkZpvy' THEN 10
       WHEN 'NIwQxYyzj3YgwkReqPwVtQMRZ' THEN 20
       WHEN 'Npr91jfj03OyPf69zhd55iU9Z' THEN 60
       WHEN 'O0M5pn2TcpRfj6B2oxUbyt1Dy' THEN 40
       WHEN 'OjukjntpQgw0MHGX1ZRmf8Kxk' THEN -30
       WHEN 'PHjZ29T9y6MllbgTIXYcZ54BR' THEN 30
       WHEN 'PKEaulJ8XmJTNctAHA5iQQOrK' THEN 10
       WHEN 'PKzllQ0u58C0ARPW5FVfIFjn5' THEN 10
       WHEN 'PMJaCZAsiEY5QZkDUDZwLW0Ag' THEN 45
       WHEN 'PR2FwIeuF1LnOZjR7D057zAVm' THEN -40
       WHEN 'PZ1NaZHOaeF38CMg2hAiAz13T' THEN -40
       WHEN 'Ptkybz4KeCg8RJhbaXo0L4aZc' THEN 10
       WHEN 'QAq64nqfXV43WW3dHBuWyE3hS' THEN -40
       WHEN 'QBb1fuBLHpIk5XJbmjd88M6nZ' THEN 70
       WHEN 'QHuLdSy72NLwum7ooADO2MPfn' THEN -40
       WHEN 'QHw9UlOLkgmwqShkEz8eFn0a4' THEN 20
       WHEN 'QZQKCT1Lsf4EerhnWqINrfrUx' THEN 50
       WHEN 'QZShAI95uZ5wI2zoGEnhszphk' THEN -40
       WHEN 'QbJSFxDcDH8cN9mOaFBGzhqyw' THEN 10
       WHEN 'QhRBSWeJUQOiCFsAOhV4nEMXW' THEN 20
       WHEN 'R3iRpAO5soxw3VEo7v0bMHKe5' THEN 20
       WHEN 'RS4gNpdASiFBTqrm1uX502Adv' THEN 10
       WHEN 'RS9CWpNy7ndZtnfz41V5l87qF' THEN 10
       WHEN 'RXfbDvMlWlXln2x7tfHjN5Ltw' THEN 10
       WHEN 'RYMQla923ePXfK2f2MPRgnrwX' THEN 10
       WHEN 'Rf85XrSPPIiUmSJUeMqbBqjUC' THEN -40
       WHEN 'RfFh4AvOxxrRr9fjJnl5UoYW6' THEN -40
       WHEN 'S7WJZF8mmEZHJLBHD5n8dihMP' THEN 30
       WHEN 'S8yHBT3YraRrSq2MPJ5Jfv9en' THEN 20
       WHEN 'S98GviCyqSdMjeX4ZtBYkVnaa' THEN 30
       WHEN 'SA9F2ImygaQyPm1uWmixWBFKe' THEN -30
       WHEN 'SGHRqYXz91NJSVMD8DX5Q0rLU' THEN 20
       WHEN 'SJl2Kyse5yE63LmIrnCwGiy03' THEN 10
       WHEN 'ScLpDXEQG9IwykTGBtQagNLWm' THEN 10
       WHEN 'Sd0MIrc4zz5QnB92AC2zEdyMg' THEN 30
       WHEN 'SsgQRiZVS7A6VhRsQp3xpwpXp' THEN -40
       WHEN 'T8XhbettTfzoivo2NvjmYmiHV' THEN 10
       WHEN 'TKuNJ8pNmve7yHBZBFnETIp41' THEN 1
       WHEN 'TLjE0gnYHoVnUXfr7IVLG9f4y' THEN -30
       WHEN 'TOggPyNEoSW6l1WGts07M3rX8' THEN -40
       WHEN 'TTit1zHs1u6piKPWnoqQbhYuq' THEN -40
       WHEN 'TZK88uV8r9cCVCWNcL0JLgawU' THEN 10
       WHEN 'TaaRG8bb5284LjrGnrI5kVxgG' THEN -40
       WHEN 'TlCQgqM3yeoFIWc5K7VMWrSH5' THEN -40
       WHEN 'TnHE7EBvbYZ3DTJryjQBgUl0W' THEN 60
       WHEN 'TnUDfvrVML2PmyPV6Z6aJc3vm' THEN 20
       WHEN 'Tzjmpj2fxdczzekx5UVQQyrk7' THEN -40
       WHEN 'UD6bNxfIMu4xPcAuXoSeku15B' THEN 10
       WHEN 'UH8V8F3IlFxfNq4C21omziRoc' THEN -50
       WHEN 'UTybg3DtZ8iYHYbVsBZneWmtl' THEN 70
       WHEN 'UiXgfpCYArn3YqA9Cij6sGnYv' THEN -30
       WHEN 'Uoaf2ugRxS1nFYeyZBvyfjuz2' THEN 10
       WHEN 'UsPlnTDXmp3ixWLi95BdjN3Bb' THEN 30
       WHEN 'UtrzRSA5qRYcce558Fx6yKtZn' THEN 10
       WHEN 'Uynq7XaAXCwFLQ8nudk2GGBwV' THEN -40
       WHEN 'VCdiwzs2eOFnXNJdAztL3fhI3' THEN 70
       WHEN 'VFMnMp6D3FlL9B4XehvV7xV4L' THEN 20
       WHEN 'VK2xepu0Ne3ewWGZpCwwT04KQ' THEN 10
       WHEN 'VWadsaRTaKyOsgb370usdp8Tj' THEN -40
       WHEN 'VfHOeCvKIDx6tR85ato77xFZt' THEN -40
       WHEN 'VmpMJLX5fCSvGn3spmfh8DGnX' THEN -40
       WHEN 'W7MDaTMptdkmWAyYUGQwdl1xI' THEN 30
       WHEN 'WOU7EQeEiVqOrtZn8JGpLlNgW' THEN 5
       WHEN 'WSZmoYty86DttAWSUGsuNwGT9' THEN 30
       WHEN 'WecN697pKxfs3jKZjB2mbjyB4' THEN 10
       WHEN 'Wp7uiYI2wjtPV7IZ2neabhV41' THEN -50
       WHEN 'WtyFAriI8WlnDtTPU37wEiElw' THEN 70
       WHEN 'Wxu3N7vnpOtvs4KH8Z0w4e8CM' THEN 60
       WHEN 'WzmdeYSXeAz4C3N18gJjSD4QE' THEN 20
       WHEN 'X25rBggep82pbsKYI8NOB6GtY' THEN 10
       WHEN 'X9PQzdBlUi0owzkNgX4inr8BT' THEN 60
       WHEN 'XDFMdHsIF3DHQLOmB4eu3r2d3' THEN -30
       WHEN 'XMWAWn08aDCRR00XhxqAtX1OZ' THEN 10
       WHEN 'XQ07WfvOMqcLIdbR9O6izofZO' THEN -30
       WHEN 'XUDtbnDB9QSwEyMe8HR3DBaz3' THEN 10
       WHEN 'Y1VgfLzOuBResv3qU4Y3HglRO' THEN 20
       WHEN 'YOTGg6Bfg4nYwKZSLLQPmMveW' THEN 35
       WHEN 'YRuZeoIbv0aoDxyk3ZpJsXoZ8' THEN 20
       WHEN 'YflNPzmn09a3GPsS26T9VU8cK' THEN 10
       WHEN 'Ym1yOF9TjzRvkW1WW4VfK6WJi' THEN 20
       WHEN 'YmRVlJttv53BWkN0uGk3dbpVs' THEN 70
       WHEN 'Yo8zlrxQRS0eIhoZ05yH6tZmy' THEN 30
       WHEN 'YwGTfILhxc6Rhzkt3O70Q8zas' THEN 70
       WHEN 'Yy2Y0FqpoMV0WBNgMyiKkbHZl' THEN 30
       WHEN 'Z1Wk3fCzon67AuclicjpTj3zx' THEN 4
       WHEN 'ZAg6NS9endmGguHmCqiTsQ1Dm' THEN 10
       WHEN 'ZCfLJKy710o8cwKSQzBgzKtC8' THEN 10
       WHEN 'ZEuKjcnzz5p26I0VCkzmXIYLk' THEN -50
       WHEN 'ZNo53ZAUv5URVmKDqlrqNNlXR' THEN -40
       WHEN 'ZY4qRQ3hn5RuDUihVvdNGUYYU' THEN 10
       WHEN 'Zx6OeH7GQGn9vs9qa5LILOoVq' THEN -30
       WHEN 'aKUwtB9U58UUJGWF1LDuHxWPe' THEN 10
       WHEN 'aNMDBYuR6I1ejPihMLxtxLo2w' THEN -40
       WHEN 'adRCkTwemGs3izR73RSdhIERd' THEN 10
       WHEN 'ahRwVOh6rWwF3yl2XjHDw9dAk' THEN -50
       WHEN 'alHoA5NsBdjIyTx10nlE7sg4N' THEN 50
       WHEN 'am1pfzow7Vy9XhsyOCXWng8yk' THEN 10
       WHEN 'b3sBZugs4AQESketuMUoAFU24' THEN 20
       WHEN 'bT1f3sHRJwdRhg9UVhFhVXVGQ' THEN -40
       WHEN 'bXPUhBFl44a7l6dqWVm7th72z' THEN -40
       WHEN 'bgx3dWg87kEsx2in1eT6zHEFr' THEN 10
       WHEN 'btL5Ti9TllDbPvct0FUELrYt2' THEN -40
       WHEN 'buigXlfXLlBb2rMaUDVly1p0f' THEN 30
       WHEN 'c1UG6DXXRMKtEajgUy7B3B3tn' THEN 3
       WHEN 'c9LWM4oqQnJHAch3VIAcElVhu' THEN 60
       WHEN 'cJzBnOwmNbNhMeDV7NMkPnjl7' THEN 20
       WHEN 'cUyREGUvSEYujvxhbGO60erhj' THEN 10
       WHEN 'czqBR5mu5EXjfm98afx6bXCh2' THEN 70
       WHEN 'd0qSCLpcNFMrDoEpIA5fFGpe3' THEN 20
       WHEN 'd1CUTtawYsZITqlQHJwDNJQYT' THEN -50
       WHEN 'd3M78bOF1l0vMWtNwdWuq1OdX' THEN 10
       WHEN 'd6WgjMQcQBbc2gMOeuwdd9R4f' THEN -40
       WHEN 'dQcf42aQBFFas9fvewBFWVmcN' THEN 20
       WHEN 'ePlWGiZZOyymOYjnNEFbG11qD' THEN 10
       WHEN 'et9Tm37fLfS6LjZ2V9T5sQwKM' THEN 60
       WHEN 'fB3IgQI5Y48mIyi2f6bXCMnKw' THEN 70
       WHEN 'fS69ei1K6LKc8BzKCen6f41Kj' THEN 10
       WHEN 'fcQfpFoPzwlkD71GnIBeuhjB4' THEN -40
       WHEN 'fdwx2IYdIAwI739KfS9VaVTvV' THEN -40
       WHEN 'fgmrpiNKjYU6RVc9O8SEfigVb' THEN 10
       WHEN 'finS18yMr6V2taZDnLOoevRI1' THEN -40
       WHEN 'fnSuiLeZnjEJJlIeQ0xcYIjYu' THEN 30
       WHEN 'fpcwXyqfmHacoqXGMBqGVNLyG' THEN 10
       WHEN 'g0snVdICnZVg1wXsRp7l0mp4E' THEN 60
       WHEN 'gNNy727l3DbuXiLzdjajoHpvm' THEN -40
       WHEN 'gRV7fxBtHCXSKcHMdQHxy3vsD' THEN 70
       WHEN 'gZMdVcy4CwZRdp8RFhBQF9uQS' THEN 20
       WHEN 'gfGoL2BhDeJnO08RJR4J4cb46' THEN -40
       WHEN 'ggTPBTepMw94vi7LVC1bgerRL' THEN 30
       WHEN 'gqO6Cs9S5Hc1yadBBzwLHpaTV' THEN 20
       WHEN 'grEXz8N4dxo9LYQF0IzHJyJEn' THEN -40
       WHEN 'h2ZUbWd9VAaaIMXKAztrRYwMr' THEN 20
       WHEN 'h4CpdCIW1rkXfNCnWraIVy92m' THEN 60
       WHEN 'h8maJGAdkPMEROC9i40ne4lZn' THEN 10
       WHEN 'hCWiQaEaNO177HdY531wzakAF' THEN 30
       WHEN 'hHkYnfx9DMi7gfeGH1RXhylFZ' THEN -50
       WHEN 'hVVY8pjMQU5TQZHBlUjtlsBNh' THEN -30
       WHEN 'hnmkMj5OO3o9eBZtPoh5MR4uK' THEN 10
       WHEN 'hx7VYIhtKeSMuS4M0eKTk72gN' THEN 10
       WHEN 'hyirGLudzf3jEeY3w8XDQpNpK' THEN 10
       WHEN 'i1ZZvvZ6TpqFfNP5tNxtGCfsa' THEN -40
       WHEN 'i4fjjQqIA3x51BngHep786nnl' THEN -30
       WHEN 'iPpuFEhsoOvPdlHHY4MS8ZgZW' THEN -40
       WHEN 'iZCucmwc6WU8TS79P4CwvgR1b' THEN -40
       WHEN 'ie6VWxsLDCpraVUb0LVEp3gLw' THEN 20
       WHEN 'ifc78amiwYfuYQp4hMKFhn26O' THEN -40
       WHEN 'igIiV8aAYFZ1R7hubreF2YZPR' THEN -40
       WHEN 'ipQnVAiGSKSDUAlZwVfejzjBB' THEN -40
       WHEN 'j1TnN7zQtaRcegLnIuAkyMm4G' THEN -20
       WHEN 'jCuCQUMuIEV6JKhODy4S133KP' THEN 20
       WHEN 'jeCRV5cQrLJFfgI7OilBWYZaw' THEN -30
       WHEN 'jrgcOwXzGWhfUliSFnJ9CQyIN' THEN 70
       WHEN 'k130uAIy3RSq2rdrRZwr9S4wB' THEN 70
       WHEN 'k74UVAPhxJzTxnSQgE29bVosP' THEN 20
       WHEN 'kDiRHcj4DXMBswtj5toK2KpN7' THEN 20
       WHEN 'kFCwJKIWA5cWCGrJ5MSTCLndw' THEN -40
       WHEN 'kFFA8Wy5i0sugskZowClVFkgV' THEN 20
       WHEN 'kIno24Vvj4qKz527GspUGiaKU' THEN -40
       WHEN 'ka8ibu1dy4EvDGvPqXR10B2Mk' THEN -30
       WHEN 'kaqZC3ueOv8PG6Oh6yFQYkG18' THEN 10
       WHEN 'kmQQKnmBQ4abIw4pIREsCD7Kg' THEN 10
       WHEN 'kyxxsVlcS2z1vrox1648UbDsg' THEN -40
       WHEN 'l7ldld7Ljj5BkUdAFkUxE2EqK' THEN 10
       WHEN 'lg6Ris4iIcwxqtttsBNbcRiQ8' THEN 10
       WHEN 'liG9gr3ncXLmsfA7AxG02VWQd' THEN 10
       WHEN 'lo82RWzidMkVLv0hago0DcMGe' THEN 30
       WHEN 'm05qASkGYxIroA2Z2ozavAQZM' THEN 20
       WHEN 'm2LNHANvGHKr5qYBe0enLXalH' THEN -40
       WHEN 'm4qckJFATs7hizcXNxC4DsyJ5' THEN 40
       WHEN 'mIDIbxBc4et4RYE2A5maVCQqJ' THEN 20
       WHEN 'mUZIy6rvgHmWiiUyeNlvwV48M' THEN 20
       WHEN 'mVQwmbJ00aAYO2KD6OnoCIx5M' THEN 70
       WHEN 'meJmyGfz1VG8RED6S1uFcR9LH' THEN 30
       WHEN 'n5Segk96qWC4K8JJkk49IJhHW' THEN -30
       WHEN 'nK8pYMBgMPyuuQIc4bkzht0JS' THEN 10
       WHEN 'nLzZH0Op5Lo2qHvpyZXnknAt8' THEN 30
       WHEN 'nUaAgO0d2EnG4UM1MuiccGP6L' THEN 20
       WHEN 'nl7nErT0cOiynNcg0OIKQ90IK' THEN 10
       WHEN 'o46J3FZwEP2nnx40rJsSsxiNG' THEN 10
       WHEN 'oHZfafd0s8i93n0ataEvkWoMZ' THEN 10
       WHEN 'oJgX7MSsRBtVhF7giZrK4ShlL' THEN 60
       WHEN 'oRkDCfrwVegyr93VXVuVJv225' THEN 30
       WHEN 'oZ9BZm4CaZ2JfaAzdXAWcYGe4' THEN 20
       WHEN 'oldZJC3Yw2OWAZaI047dpr6us' THEN 20
       WHEN 'p2AFPvlzC7SduH3yj8JVfOIqM' THEN 10
       WHEN 'p9zGDDlUK9PcoNq5KfnDQxTqC' THEN 10
       WHEN 'pH8BPAXdaZmystDlyugJoNOfE' THEN 10
       WHEN 'paUaSl6KFnv5ji0BKWztkTj26' THEN 20
       WHEN 'pe20PWlevTcKMmK7Yoy3VQhUn' THEN -40
       WHEN 'pvil0yHFQsp5LimS7PtBWIiRh' THEN 20
       WHEN 'pwzLQSMYHdz1cZdweWf65IYbP' THEN -30
       WHEN 'qD0yRawxbinkVmKLATIM8A9WH' THEN -40
       WHEN 'qTb2GPSMb5zU9jiZ5N41v542a' THEN -40
       WHEN 'qsbahJc8ac7HGf3rAFfKyzsjf' THEN 30
       WHEN 'qw8tMFr92Mfv6HWHolU9Yuloc' THEN 15
       WHEN 'r4f3PekWmvm7ef0eHuwf8hAKn' THEN 100
       WHEN 'reqtnAwFdgSTjn2h1qmMM3iLZ' THEN 70
       WHEN 'rhOQEaSB7hkq6swz9lGntfMHb' THEN 20
       WHEN 's123gAAkx1Icu2AdVlPh1EPSm' THEN 20
       WHEN 's5VEXVtG4Cdh5TTaZUE7RQkdF' THEN 10
       WHEN 'sBDM9WSLutuM1BhNZqxqLUFEp' THEN 10
       WHEN 'sJh1jmE1MWobI8qW604iTQ0X2' THEN -40
       WHEN 'sPrm3hsobEAho2r2x2KGzw2iF' THEN 20
       WHEN 'sciND0t39Iqpo1gibsU7t6yrm' THEN -40
       WHEN 'sd86rXZMYe1IiPQgeDL66BBw5' THEN 10
       WHEN 'ssZxiGr8JH6QJsVJAK0kkBD48' THEN 20
       WHEN 't5Dv2W3mggGf8e1tcecj3Lffv' THEN -30
       WHEN 'tAt2hCWC9lynFn7YbuIpR38O3' THEN 20
       WHEN 'tKfZH0eOumJxxZrK3vGd2OfJi' THEN 10
       WHEN 'tPv2LUIErxB5viHPO0EBG5M2e' THEN -40
       WHEN 'tQB3uoOofHJBcTKxoQx0JbByu' THEN -40
       WHEN 'tiGGNPz7IMNHoW2xbNF0KiwzY' THEN -1
       WHEN 'u6ENAj0ubjKk1NcgYKLd7ls4M' THEN -30
       WHEN 'uQvAwbnZ1JslX5HT2DZzl5fUv' THEN 100
       WHEN 'uRSGXXsCqITi08o7fCyDHrj1V' THEN 50
       WHEN 'uUWbt3nYsXkmOFc9QOK7mj03k' THEN 10
       WHEN 'uar8kzUbpovyq4wOY5cuVve9E' THEN 10
       WHEN 'uoHrz2agTULhSTlC3fpavNIGX' THEN 20
       WHEN 'utNIUHbhmVI67eZyt2JJzYkxJ' THEN 10
       WHEN 'v1VZMSsaGollzWyjbU7Cd1vrz' THEN -40
       WHEN 'v4djB1I1GEJY4x2A1hE0OQ2Hr' THEN 30
       WHEN 'v8ZwnhIk08UU3bkwrdOwcYxBS' THEN -40
       WHEN 'v9rHhxA1a5IH00AuU0OwXRncH' THEN -40
       WHEN 'vA6UuNV2p0PkuhQcASNnfbekK' THEN -50
       WHEN 'vaaAYkrc1bDeV2MeXPiI4EH0S' THEN -30
       WHEN 'vlmaeasp3lLTTHqaX00AyMRkD' THEN -40
       WHEN 'wGWc7pdP0OuZd7BdZMXIXEndd' THEN 20
       WHEN 'wOLKf0iHZiC0epZVla1XcSLNE' THEN 10
       WHEN 'wP3DZ28pMMuffcE0a15QW0IUI' THEN 10
       WHEN 'wRLYbDIrUryfSBMRDkltqGn2E' THEN 10
       WHEN 'wd4f7ZipDUgnoXWaQaesTlWBf' THEN 20
       WHEN 'wig509bi4vQxKUOUirMwzLujh' THEN -40
       WHEN 'ws1wJuClW9wzYKtA37umOVWBM' THEN -40
       WHEN 'ws9d4FoKtgJxnrcUxhmk1clqy' THEN 20
       WHEN 'xIqK7ecuCpTSQMbQ3x7yIg77L' THEN 10
       WHEN 'xODwbZrprUx0sfhkXVNZQejBX' THEN 10
       WHEN 'xSBZpbhCKbmoYSthMfG3lt9K6' THEN 10
       WHEN 'xTopKARm0sFX7HrpeHq5zuLKP' THEN 20
       WHEN 'xzNm2ekmzwW2M3T1YaMyh93Gr' THEN -40
       WHEN 'y7HYRIXYSwUZCINnMLTeP7Bwe' THEN 10
       WHEN 'y92P130J8j0aWdhUO394BOx01' THEN 20
       WHEN 'yACsldgK5TzDb4DtyC02hl6u7' THEN 20
       WHEN 'yIsVuu4nKzVCeEAw33WbEzyy3' THEN 10
       WHEN 'yMnJJmaqZAxPuMGrHkR6ytejA' THEN 50
       WHEN 'yVOpeNRkk9AfieBBP8cwHgpiq' THEN 10
       WHEN 'yrMlhkgYe6ugouRrONBRjnn9f' THEN 20
       WHEN 'z0qf2bNva2IxFKI9bKwcgJRBK' THEN 20
       WHEN 'zFQQEE5cPG0aeEywTF6xEmo0N' THEN -1
       WHEN 'zQaRI1uCoyc8c7Zd0h8FqRace' THEN 70
       WHEN 'zVhBT87IiPyUQAhADf3lfXbP4' THEN 20
       ELSE order_level
   END
 WHERE hash IN (
       '04fHhwVG9PrrY1ZPz3dnkeDpn', '0H43FiTbSEter7qf74vQroAtD', '0K9gxHTXPWUFdK8vFhrRoVMEf', '0Q5SIFCwNOUU3oVRwxdtljTXw', '0UnRaHMd0NWCa6YGST3l7Eh1g',
       '0WjDbefOHKzl6sIIefoJ1YLA8', '0ZbmQFSw67WlgxilLrMbCKWbA', '0iWAEPHFUXKJUfS2u7Ixbmy8N', '0scRWTWV0IDXBSttepiqlVPM4', '18x7t6l3m07WCj1UI8Bvm9hJH',
       '1IbgqJw7Vhd6iBMFAk6JKoPYY', '1bCRghFiv3rWPoucdZei4VtGX', '1oUuKFn9B18Pb1RusPZBN9xTe', '2UA9ZOJkf5i8DNR23xG4DHSFU', '2Wzce0U821wueBsPONs7HJEqA',
       '2eNUAcDvJMjlfk7riHTlmYlZK', '3En7gxqikyj0lDvb06nTeL76r', '3fJyHQaR4YmEWL22p0LqtkZ84', '3nFkDtr4fC7MmipTUQ5VPxxD2', '3tP4B2OG6BY6q4h5sgT8tHzSP',
       '3xyOuKCWcAgPbXb5V3iu89G8R', '431xiCfCzJhpdQ1zWWTwfPV0d', '4nHe7vLCyTvnTVxGq3WCeP94O', '56wxwn9p9vqwmHQnc8xDJh61T', '5BxDuM3Hs7KEEI8J3DHUuLUUZ',
       '5FsjngJ2i8CBlUmv3n3nheCzw', '5HJNnOYJufMiuqdKo6NBWhvJv', '5KmUuYpw0vbOyDudRnQfYolGw', '5PRWvzsPOSPxc2dkKdGl5Bn01', '5SxXDBw0UCj7nHM8WpaIUe8sQ',
       '5eyZiNRNLGKLz9cfaB4xcU1gN', '5kyj9yQJsMnAtxnnebMCGw4ty', '5m3xxLptg6P0eoyFTDSdCb6M6', '5nRhqDwQj69RoEPYa56MUCtuJ', '5sYTsgdPOoo4FAyjaVMwexemw',
       '5z18ZNO2rLMVz1n5YKfw2U3cX', '68Ahk466hcLqq5a6dsjzQDu32', '6KDM9aYb9BghzwALUgrwkalg1', '6KNDr5hQW04fTkoPdjVgWoui2', '6SPXrlfq8g3Jfc0bVoGY8Jtwh',
       '6pHjfPCD61Hrn7bvo9DFgXK6q', '6zespx3i57jzpWzntDdXnnOLr', '783mW0WFqioFcx7FkruTyTiOj', '78kzeAtXVZYSHcWapDlqvANgX', '7G4c2vTlbuk1w4y6XTOSy7m91',
       '7K1ZHVvIJC3br9LTuPF1uox4W', '7SXNyXJedO0Qd3xxYCLPIp25Q', '7SdKkAeEF7NAWXJQcqxILcJf3', '7qUfA6NDzAEvVnXDUNriv8uMf', '8RmNn6FhNJkNUIKjjQbgOOtsK',
       '8ucq6MsuWZ67oUDENcvamHpfa', '9GaNLUP6GjXZEMwW47Ej94ydG', '9Ib8Qj1kFqXa5RjJLBf77ojuo', '9do5FOPX095tvW848B4LmsVdk', '9dzISTwUbi7DaoSevMBqypoEF',
       '9knHNP8FaXrqXlMxzFHD11HhK', '9vD5h1KzQ2tzmUDYSSBumH5Pe', '9wrAnviVvqbwaXtAqlLYVdPua', 'A0eUOQKdc7szpYxcHAzH3XNaP', 'AKEyYvWcywjtMS37iDCP2dXD7',
       'ANRoZgPaNC4P3J5XrTvcuJNUj', 'ATEVY3Z6MUn9bM2cru9WOosYU', 'AUITj7M2GVa6k2uuAP5poOmmV', 'AWmlxbXlAmqHYKjZFGJwukgFD', 'AccPVuJXrtV5haTDbJM3SWa1w',
       'AeeOl9wgz1PaL4BXCxORHTn4U', 'Ah72VP854vi2HRV8vLe4wEDga', 'AjteMzLw5mPZ3TnN2vzKzMIh1', 'AmIlj7XdNvl4stFwAGmAUxgdD', 'AoRRUkuoV57qk4yZaeYUwdnfT',
       'AonDxqjFngQxERLHu4RyMIwPt', 'Aruk8VT0rWJa09jR6XEIqVv20', 'Atd5Jxk6Suh3rF66oB11rLjcJ', 'B4pSqz6puWXe0zMo7ijGPmHi2', 'B7fbHIUo4ikK3z2dEZlIf5Vd1',
       'B94x2j1tJ9PbcZ70yrw9kEh14', 'BQ5g83kqpx1fpq135kStX1ApA', 'BdHwvuhobwg1O2R4gag1j907A', 'BuL2FJlco7ERw1xLfKIKIbJ9w', 'BvNnQyNASZGCng9ARMZOni6oc',
       'C0MXWajdgUWe4BgmIItuzkztT', 'CGbiYLDSduXZEMNjdgwHLJve5', 'CGvo2TE2nMfFoAefUY16pA7A3', 'CyVSnDimrrRKT5k41J4lL5NxR', 'D1BJjzlyByFncYeFzFiWdahUd',
       'D1tTYQnBNIfovJqXxe53cY8rL', 'D24NopCZ2ZVB7m4NKOFBmkefZ', 'D2YoAKrCx5l0KBCxxO03OBBa0', 'DHqlWwlWEbCWK0qtc8PKdmqd4', 'DThPPme0RmFN8O3KYmnxM5QwV',
       'DaqMXOQ8sVoORdMxj8jHCXSrJ', 'Dcze4UXqXzjlcfNkuhe2FQWEs', 'DlUf2zEfKyxKMfksXBO3Vj4cL', 'DxDCu2BfzIuDbHZazIRBrQWPU', 'E7Vrns8EYm4ySgoMm5IxBg4Xk',
       'EFejmdZcpktcmVLLDgU93XV0n', 'EIem0NZ4rYQjtFoXtyaM3geKg', 'EL1vjsl9GbSVHaebM4ZmxEqDz', 'EWTjLIbzcjqeU3WVMesfeYGgn', 'Efqqkgxp6bn4PxIgcx13UjOSD',
       'Elxs6BXaqiPIizW7rMDFOsZeR', 'En5aJSJlqdA2cVyfFV8ohLr1l', 'FC3Qpp6HNuanLVpxg4ATeM3xs', 'FKRYgTFiV659MbyGKO8Cacy9S', 'FQCCcYpO8CEvP5I5RBuVWw3L4',
       'FQIjOdxG3cQuVLgK9jIp9CSDL', 'FbwC1JFJU2oYvPnlQxga5pKL6', 'Ffk7fhUVJgQa2us0pnnGY6KbX', 'FmD92YIX1ON51aDO5IA4r9nen', 'FwIRzpg4TJifWMGi3PLrScVjx',
       'Fzcn8NfiURGFEAcw54ESXihLO', 'G6nOpLLUGHZQnqVAxrmnD0J6s', 'GLMSGE6l8X1vT9vtIj1WM5FNy', 'GcZ6ESCQq5svAcR7bFZ1D4Rrn', 'GnfRICA26MQKmMAYu36Iw1TTY',
       'Gt4oxrygqLJG5xEUlN0rfKGVV', 'HWAAblvmNrVaKL9YxvRi7spLt', 'HmuCl6xHKaNqruTCywatzXjxv', 'HqUDE5LwovLPaQXm1rJy4uwxN', 'HxPBSZJmQhIIcDikX1M0Hg0bR',
       'I4BR4k8FB5Y5VfQXVuZ1WhCUF', 'I6Rl8V7QkDxlylrfbXfJ7M6SC', 'I9erh70NYjNpSqsNX3QFmo25X', 'IAmp6Ks28Wkuezz0qlROOgZM9', 'IUbYAxM01UCUdNxrpJN3FAPHs',
       'IYw2dW9oriP0jyPac4e0VoTGR', 'IwXaK1FAY4OzCTOAm36dW9fqF', 'JFpwxiXWC2D3xAinLiGcMTrai', 'Jfn2JQ3k5e76TMF9Rd8Lwa7iC', 'JkcLmRgN5os4s2GikjZp3hBKS',
       'Jp7RCXeJvMeuYbg2yx6vVQHQa', 'JuSLuxmxMWRVAPwsCzOsMxlZP', 'K2Vl552Sf8ZYQlWP93ljkr8e2', 'KIXCh6ifmI6rIgaoG72UHJ50w', 'KkHE6gYczzu7dB6S92zKjkrnE',
       'L3jqVoL8SF6fLY3BEQA7QqgWZ', 'LAlb0GTs7QW1IYpin21AI4wby', 'LB0vtTBZuw8szvZH4NAQP1dAD', 'LPjtACX15NifXi5158A98djd8', 'LignlEorwgqtapYbDto1XBOnB',
       'Lo4dKr9cVN4i5kbIzHZP8nn46', 'Lv2uT3AdmaCcbysO16aTSQ3nE', 'LxyARt0dcceCerjO3MFX1Arwo', 'MBUiy1097EaZ7VHPtwNTiiWFx', 'MPiEXxaOi65sRSRJWjybGvazz',
       'MQmpUufEgI6pGRHeYZxcRyamI', 'MdvVORnC3vjX4s7S8p7NPvSNC', 'Mj9uRZBbw1qcE6DsBIgDio1eJ', 'MtTFEx4iRLR1hvahmmvOOvUMk', 'N9bL7tgLVLPriBcXKzIiylfEx',
       'NFc9RYCAV9WSBvnR7HpNkZpvy', 'NIwQxYyzj3YgwkReqPwVtQMRZ', 'Npr91jfj03OyPf69zhd55iU9Z', 'O0M5pn2TcpRfj6B2oxUbyt1Dy', 'OjukjntpQgw0MHGX1ZRmf8Kxk',
       'PHjZ29T9y6MllbgTIXYcZ54BR', 'PKEaulJ8XmJTNctAHA5iQQOrK', 'PKzllQ0u58C0ARPW5FVfIFjn5', 'PMJaCZAsiEY5QZkDUDZwLW0Ag', 'PR2FwIeuF1LnOZjR7D057zAVm',
       'PZ1NaZHOaeF38CMg2hAiAz13T', 'Ptkybz4KeCg8RJhbaXo0L4aZc', 'QAq64nqfXV43WW3dHBuWyE3hS', 'QBb1fuBLHpIk5XJbmjd88M6nZ', 'QHuLdSy72NLwum7ooADO2MPfn',
       'QHw9UlOLkgmwqShkEz8eFn0a4', 'QZQKCT1Lsf4EerhnWqINrfrUx', 'QZShAI95uZ5wI2zoGEnhszphk', 'QbJSFxDcDH8cN9mOaFBGzhqyw', 'QhRBSWeJUQOiCFsAOhV4nEMXW',
       'R3iRpAO5soxw3VEo7v0bMHKe5', 'RS4gNpdASiFBTqrm1uX502Adv', 'RS9CWpNy7ndZtnfz41V5l87qF', 'RXfbDvMlWlXln2x7tfHjN5Ltw', 'RYMQla923ePXfK2f2MPRgnrwX',
       'Rf85XrSPPIiUmSJUeMqbBqjUC', 'RfFh4AvOxxrRr9fjJnl5UoYW6', 'S7WJZF8mmEZHJLBHD5n8dihMP', 'S8yHBT3YraRrSq2MPJ5Jfv9en', 'S98GviCyqSdMjeX4ZtBYkVnaa',
       'SA9F2ImygaQyPm1uWmixWBFKe', 'SGHRqYXz91NJSVMD8DX5Q0rLU', 'SJl2Kyse5yE63LmIrnCwGiy03', 'ScLpDXEQG9IwykTGBtQagNLWm', 'Sd0MIrc4zz5QnB92AC2zEdyMg',
       'SsgQRiZVS7A6VhRsQp3xpwpXp', 'T8XhbettTfzoivo2NvjmYmiHV', 'TKuNJ8pNmve7yHBZBFnETIp41', 'TLjE0gnYHoVnUXfr7IVLG9f4y', 'TOggPyNEoSW6l1WGts07M3rX8',
       'TTit1zHs1u6piKPWnoqQbhYuq', 'TZK88uV8r9cCVCWNcL0JLgawU', 'TaaRG8bb5284LjrGnrI5kVxgG', 'TlCQgqM3yeoFIWc5K7VMWrSH5', 'TnHE7EBvbYZ3DTJryjQBgUl0W',
       'TnUDfvrVML2PmyPV6Z6aJc3vm', 'Tzjmpj2fxdczzekx5UVQQyrk7', 'UD6bNxfIMu4xPcAuXoSeku15B', 'UH8V8F3IlFxfNq4C21omziRoc', 'UTybg3DtZ8iYHYbVsBZneWmtl',
       'UiXgfpCYArn3YqA9Cij6sGnYv', 'Uoaf2ugRxS1nFYeyZBvyfjuz2', 'UsPlnTDXmp3ixWLi95BdjN3Bb', 'UtrzRSA5qRYcce558Fx6yKtZn', 'Uynq7XaAXCwFLQ8nudk2GGBwV',
       'VCdiwzs2eOFnXNJdAztL3fhI3', 'VFMnMp6D3FlL9B4XehvV7xV4L', 'VK2xepu0Ne3ewWGZpCwwT04KQ', 'VWadsaRTaKyOsgb370usdp8Tj', 'VfHOeCvKIDx6tR85ato77xFZt',
       'VmpMJLX5fCSvGn3spmfh8DGnX', 'W7MDaTMptdkmWAyYUGQwdl1xI', 'WOU7EQeEiVqOrtZn8JGpLlNgW', 'WSZmoYty86DttAWSUGsuNwGT9', 'WecN697pKxfs3jKZjB2mbjyB4',
       'Wp7uiYI2wjtPV7IZ2neabhV41', 'WtyFAriI8WlnDtTPU37wEiElw', 'Wxu3N7vnpOtvs4KH8Z0w4e8CM', 'WzmdeYSXeAz4C3N18gJjSD4QE', 'X25rBggep82pbsKYI8NOB6GtY',
       'X9PQzdBlUi0owzkNgX4inr8BT', 'XDFMdHsIF3DHQLOmB4eu3r2d3', 'XMWAWn08aDCRR00XhxqAtX1OZ', 'XQ07WfvOMqcLIdbR9O6izofZO', 'XUDtbnDB9QSwEyMe8HR3DBaz3',
       'Y1VgfLzOuBResv3qU4Y3HglRO', 'YOTGg6Bfg4nYwKZSLLQPmMveW', 'YRuZeoIbv0aoDxyk3ZpJsXoZ8', 'YflNPzmn09a3GPsS26T9VU8cK', 'Ym1yOF9TjzRvkW1WW4VfK6WJi',
       'YmRVlJttv53BWkN0uGk3dbpVs', 'Yo8zlrxQRS0eIhoZ05yH6tZmy', 'YwGTfILhxc6Rhzkt3O70Q8zas', 'Yy2Y0FqpoMV0WBNgMyiKkbHZl', 'Z1Wk3fCzon67AuclicjpTj3zx',
       'ZAg6NS9endmGguHmCqiTsQ1Dm', 'ZCfLJKy710o8cwKSQzBgzKtC8', 'ZEuKjcnzz5p26I0VCkzmXIYLk', 'ZNo53ZAUv5URVmKDqlrqNNlXR', 'ZY4qRQ3hn5RuDUihVvdNGUYYU',
       'Zx6OeH7GQGn9vs9qa5LILOoVq', 'aKUwtB9U58UUJGWF1LDuHxWPe', 'aNMDBYuR6I1ejPihMLxtxLo2w', 'adRCkTwemGs3izR73RSdhIERd', 'ahRwVOh6rWwF3yl2XjHDw9dAk',
       'alHoA5NsBdjIyTx10nlE7sg4N', 'am1pfzow7Vy9XhsyOCXWng8yk', 'b3sBZugs4AQESketuMUoAFU24', 'bT1f3sHRJwdRhg9UVhFhVXVGQ', 'bXPUhBFl44a7l6dqWVm7th72z',
       'bgx3dWg87kEsx2in1eT6zHEFr', 'btL5Ti9TllDbPvct0FUELrYt2', 'buigXlfXLlBb2rMaUDVly1p0f', 'c1UG6DXXRMKtEajgUy7B3B3tn', 'c9LWM4oqQnJHAch3VIAcElVhu',
       'cJzBnOwmNbNhMeDV7NMkPnjl7', 'cUyREGUvSEYujvxhbGO60erhj', 'czqBR5mu5EXjfm98afx6bXCh2', 'd0qSCLpcNFMrDoEpIA5fFGpe3', 'd1CUTtawYsZITqlQHJwDNJQYT',
       'd3M78bOF1l0vMWtNwdWuq1OdX', 'd6WgjMQcQBbc2gMOeuwdd9R4f', 'dQcf42aQBFFas9fvewBFWVmcN', 'ePlWGiZZOyymOYjnNEFbG11qD', 'et9Tm37fLfS6LjZ2V9T5sQwKM',
       'fB3IgQI5Y48mIyi2f6bXCMnKw', 'fS69ei1K6LKc8BzKCen6f41Kj', 'fcQfpFoPzwlkD71GnIBeuhjB4', 'fdwx2IYdIAwI739KfS9VaVTvV', 'fgmrpiNKjYU6RVc9O8SEfigVb',
       'finS18yMr6V2taZDnLOoevRI1', 'fnSuiLeZnjEJJlIeQ0xcYIjYu', 'fpcwXyqfmHacoqXGMBqGVNLyG', 'g0snVdICnZVg1wXsRp7l0mp4E', 'gNNy727l3DbuXiLzdjajoHpvm',
       'gRV7fxBtHCXSKcHMdQHxy3vsD', 'gZMdVcy4CwZRdp8RFhBQF9uQS', 'gfGoL2BhDeJnO08RJR4J4cb46', 'ggTPBTepMw94vi7LVC1bgerRL', 'gqO6Cs9S5Hc1yadBBzwLHpaTV',
       'grEXz8N4dxo9LYQF0IzHJyJEn', 'h2ZUbWd9VAaaIMXKAztrRYwMr', 'h4CpdCIW1rkXfNCnWraIVy92m', 'h8maJGAdkPMEROC9i40ne4lZn', 'hCWiQaEaNO177HdY531wzakAF',
       'hHkYnfx9DMi7gfeGH1RXhylFZ', 'hVVY8pjMQU5TQZHBlUjtlsBNh', 'hnmkMj5OO3o9eBZtPoh5MR4uK', 'hx7VYIhtKeSMuS4M0eKTk72gN', 'hyirGLudzf3jEeY3w8XDQpNpK',
       'i1ZZvvZ6TpqFfNP5tNxtGCfsa', 'i4fjjQqIA3x51BngHep786nnl', 'iPpuFEhsoOvPdlHHY4MS8ZgZW', 'iZCucmwc6WU8TS79P4CwvgR1b', 'ie6VWxsLDCpraVUb0LVEp3gLw',
       'ifc78amiwYfuYQp4hMKFhn26O', 'igIiV8aAYFZ1R7hubreF2YZPR', 'ipQnVAiGSKSDUAlZwVfejzjBB', 'j1TnN7zQtaRcegLnIuAkyMm4G', 'jCuCQUMuIEV6JKhODy4S133KP',
       'jeCRV5cQrLJFfgI7OilBWYZaw', 'jrgcOwXzGWhfUliSFnJ9CQyIN', 'k130uAIy3RSq2rdrRZwr9S4wB', 'k74UVAPhxJzTxnSQgE29bVosP', 'kDiRHcj4DXMBswtj5toK2KpN7',
       'kFCwJKIWA5cWCGrJ5MSTCLndw', 'kFFA8Wy5i0sugskZowClVFkgV', 'kIno24Vvj4qKz527GspUGiaKU', 'ka8ibu1dy4EvDGvPqXR10B2Mk', 'kaqZC3ueOv8PG6Oh6yFQYkG18',
       'kmQQKnmBQ4abIw4pIREsCD7Kg', 'kyxxsVlcS2z1vrox1648UbDsg', 'l7ldld7Ljj5BkUdAFkUxE2EqK', 'lg6Ris4iIcwxqtttsBNbcRiQ8', 'liG9gr3ncXLmsfA7AxG02VWQd',
       'lo82RWzidMkVLv0hago0DcMGe', 'm05qASkGYxIroA2Z2ozavAQZM', 'm2LNHANvGHKr5qYBe0enLXalH', 'm4qckJFATs7hizcXNxC4DsyJ5', 'mIDIbxBc4et4RYE2A5maVCQqJ',
       'mUZIy6rvgHmWiiUyeNlvwV48M', 'mVQwmbJ00aAYO2KD6OnoCIx5M', 'meJmyGfz1VG8RED6S1uFcR9LH', 'n5Segk96qWC4K8JJkk49IJhHW', 'nK8pYMBgMPyuuQIc4bkzht0JS',
       'nLzZH0Op5Lo2qHvpyZXnknAt8', 'nUaAgO0d2EnG4UM1MuiccGP6L', 'nl7nErT0cOiynNcg0OIKQ90IK', 'o46J3FZwEP2nnx40rJsSsxiNG', 'oHZfafd0s8i93n0ataEvkWoMZ',
       'oJgX7MSsRBtVhF7giZrK4ShlL', 'oRkDCfrwVegyr93VXVuVJv225', 'oZ9BZm4CaZ2JfaAzdXAWcYGe4', 'oldZJC3Yw2OWAZaI047dpr6us', 'p2AFPvlzC7SduH3yj8JVfOIqM',
       'p9zGDDlUK9PcoNq5KfnDQxTqC', 'pH8BPAXdaZmystDlyugJoNOfE', 'paUaSl6KFnv5ji0BKWztkTj26', 'pe20PWlevTcKMmK7Yoy3VQhUn', 'pvil0yHFQsp5LimS7PtBWIiRh',
       'pwzLQSMYHdz1cZdweWf65IYbP', 'qD0yRawxbinkVmKLATIM8A9WH', 'qTb2GPSMb5zU9jiZ5N41v542a', 'qsbahJc8ac7HGf3rAFfKyzsjf', 'qw8tMFr92Mfv6HWHolU9Yuloc',
       'r4f3PekWmvm7ef0eHuwf8hAKn', 'reqtnAwFdgSTjn2h1qmMM3iLZ', 'rhOQEaSB7hkq6swz9lGntfMHb', 's123gAAkx1Icu2AdVlPh1EPSm', 's5VEXVtG4Cdh5TTaZUE7RQkdF',
       'sBDM9WSLutuM1BhNZqxqLUFEp', 'sJh1jmE1MWobI8qW604iTQ0X2', 'sPrm3hsobEAho2r2x2KGzw2iF', 'sciND0t39Iqpo1gibsU7t6yrm', 'sd86rXZMYe1IiPQgeDL66BBw5',
       'ssZxiGr8JH6QJsVJAK0kkBD48', 't5Dv2W3mggGf8e1tcecj3Lffv', 'tAt2hCWC9lynFn7YbuIpR38O3', 'tKfZH0eOumJxxZrK3vGd2OfJi', 'tPv2LUIErxB5viHPO0EBG5M2e',
       'tQB3uoOofHJBcTKxoQx0JbByu', 'tiGGNPz7IMNHoW2xbNF0KiwzY', 'u6ENAj0ubjKk1NcgYKLd7ls4M', 'uQvAwbnZ1JslX5HT2DZzl5fUv', 'uRSGXXsCqITi08o7fCyDHrj1V',
       'uUWbt3nYsXkmOFc9QOK7mj03k', 'uar8kzUbpovyq4wOY5cuVve9E', 'uoHrz2agTULhSTlC3fpavNIGX', 'utNIUHbhmVI67eZyt2JJzYkxJ', 'v1VZMSsaGollzWyjbU7Cd1vrz',
       'v4djB1I1GEJY4x2A1hE0OQ2Hr', 'v8ZwnhIk08UU3bkwrdOwcYxBS', 'v9rHhxA1a5IH00AuU0OwXRncH', 'vA6UuNV2p0PkuhQcASNnfbekK', 'vaaAYkrc1bDeV2MeXPiI4EH0S',
       'vlmaeasp3lLTTHqaX00AyMRkD', 'wGWc7pdP0OuZd7BdZMXIXEndd', 'wOLKf0iHZiC0epZVla1XcSLNE', 'wP3DZ28pMMuffcE0a15QW0IUI', 'wRLYbDIrUryfSBMRDkltqGn2E',
       'wd4f7ZipDUgnoXWaQaesTlWBf', 'wig509bi4vQxKUOUirMwzLujh', 'ws1wJuClW9wzYKtA37umOVWBM', 'ws9d4FoKtgJxnrcUxhmk1clqy', 'xIqK7ecuCpTSQMbQ3x7yIg77L',
       'xODwbZrprUx0sfhkXVNZQejBX', 'xSBZpbhCKbmoYSthMfG3lt9K6', 'xTopKARm0sFX7HrpeHq5zuLKP', 'xzNm2ekmzwW2M3T1YaMyh93Gr', 'y7HYRIXYSwUZCINnMLTeP7Bwe',
       'y92P130J8j0aWdhUO394BOx01', 'yACsldgK5TzDb4DtyC02hl6u7', 'yIsVuu4nKzVCeEAw33WbEzyy3', 'yMnJJmaqZAxPuMGrHkR6ytejA', 'yVOpeNRkk9AfieBBP8cwHgpiq',
       'yrMlhkgYe6ugouRrONBRjnn9f', 'z0qf2bNva2IxFKI9bKwcgJRBK', 'zFQQEE5cPG0aeEywTF6xEmo0N', 'zQaRI1uCoyc8c7Zd0h8FqRace', 'zVhBT87IiPyUQAhADf3lfXbP4'
 );

-- A few paths also exist twice with different letter case. Apply the same
-- order levels to those duplicates so both rows sort identically.
UPDATE albums
   SET order_level = CASE lower(trim(path, '/'))
       WHEN 'unsplash/1.winter' THEN 1
       WHEN 'unsplash/2.city' THEN 2
       WHEN 'unsplash/3.road' THEN 3
       WHEN 'unsplash/4.water' THEN 4
       WHEN 'unsplash/5.nature' THEN 5
       WHEN 'unsplash/6.space' THEN 6
       ELSE order_level
   END
 WHERE lower(trim(path, '/')) IN (
       'unsplash/1.winter',
       'unsplash/2.city',
       'unsplash/3.road',
       'unsplash/4.water',
       'unsplash/5.nature',
       'unsplash/6.space'
 );

-- The lowercase duplicate of this album was created from the same folder but
-- never received the R18G level that the old database stored on the other
-- row. Keep both copies consistent with MySQL.
UPDATE albums
   SET rating_level = 50
 WHERE rating_level IS NULL AND lower(trim(path, '/')) = 'unsplash/0.abstract';
