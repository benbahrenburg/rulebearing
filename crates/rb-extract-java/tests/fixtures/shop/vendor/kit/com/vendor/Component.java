package com.vendor;

import java.lang.annotation.Retention;
import java.lang.annotation.RetentionPolicy;

@Retention(RetentionPolicy.RUNTIME)
@Indexed
public @interface Component {
    String value() default "";
}
